//! The judge judged: the reference stub passes every case, and with any one seeded
//! fault fails at least one case of the group the fault is seeded for.

use crate::drive::Driver;
use crate::judge::{self, CaseResult, Options, Outcome};
use crate::stub::fault::{Fault, On, FAULTS};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The judge's own binary, run as the stub.
pub fn stub_options(
    bin: &Path,
    corpus: &Path,
    out: PathBuf,
    fault: Option<&Fault>,
    jobs: usize,
) -> Options {
    Options {
        corpus: corpus.to_owned(),
        driver: Driver {
            bin: bin.to_owned(),
            fault: fault.map(|f| f.name.to_owned()),
        },
        out,
        only: fault.map(|f| f.group.to_owned()),
        on: fault.map_or(On::Any, |f| f.on),
        stop_at_failure: false,
        jobs,
    }
}

/// The cases of the fault's group that fail with the fault. With `first`, stops at
/// the first.
pub fn caught(
    bin: &Path,
    corpus: &Path,
    out: PathBuf,
    fault: &Fault,
    first: bool,
) -> Result<Vec<CaseResult>, String> {
    let mut opts = stub_options(bin, corpus, out, Some(fault), 1);
    opts.stop_at_failure = first;
    let run = judge::run(&opts)?;
    Ok(run.results.into_iter().filter(CaseResult::failed).collect())
}

type Found = (&'static Fault, Result<Vec<CaseResult>, String>);

pub struct Detection {
    /// Cases the stub without a fault fails: the judge is too strict there.
    pub over_strict: Vec<CaseResult>,
    /// Per fault, the cases of its group that catch it.
    pub faults: Vec<(&'static Fault, Vec<CaseResult>)>,
}

impl Detection {
    pub fn missed(&self) -> Vec<&'static Fault> {
        self.faults
            .iter()
            .filter(|(_, c)| c.is_empty())
            .map(|(f, _)| *f)
            .collect()
    }

    pub fn ok(&self) -> bool {
        self.over_strict.is_empty() && self.missed().is_empty()
    }
}

/// The control and every fault, each on every case of its group.
pub fn detect(bin: &Path, corpus: &Path, out: &Path, jobs: usize) -> Result<Detection, String> {
    let control = judge::run(&stub_options(bin, corpus, out.join("control"), None, jobs))?;
    crate::report::write(
        &control.results,
        &out.join("control"),
        corpus,
        "The reference stub without a fault.",
    )?;
    let over_strict = control
        .results
        .into_iter()
        .filter(CaseResult::failed)
        .collect();
    let queue = Mutex::new(FAULTS.iter().collect::<Vec<_>>());
    let found: Mutex<Vec<Found>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(|| loop {
                let Some(fault) = queue.lock().ok().and_then(|mut q| q.pop()) else {
                    return;
                };
                let r = caught(
                    bin,
                    corpus,
                    out.join("faults").join(fault.name),
                    fault,
                    false,
                );
                if let Ok(mut f) = found.lock() {
                    f.push((fault, r));
                }
            });
        }
    });
    let mut faults = Vec::new();
    for (fault, r) in found.into_inner().unwrap_or_default() {
        faults.push((fault, r?));
    }
    let position = |f: &Fault| FAULTS.iter().position(|x| x.name == f.name).unwrap_or(0);
    faults.sort_by_key(|(f, _)| position(f));
    Ok(Detection {
        over_strict,
        faults,
    })
}

pub fn detection_table(d: &Detection) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<6}{:<30}{:>7}  First case that catches it",
        "Group", "Fault", "Caught"
    );
    for (fault, cases) in &d.faults {
        let first = cases
            .first()
            .map_or_else(|| "MISSED".to_owned(), CaseResult::name);
        let _ = writeln!(
            out,
            "{:<6}{:<30}{:>7}  {first}",
            fault.group,
            fault.name,
            cases.len()
        );
    }
    for r in &d.over_strict {
        if let Outcome::Fail(why) = &r.outcome {
            let _ = writeln!(out, "OVER-STRICT {}: {why}", r.name());
        }
    }
    let _ = writeln!(
        out,
        "\n{} faults, {} missed, {} cases the control fails",
        d.faults.len(),
        d.missed().len(),
        d.over_strict.len()
    );
    out
}

pub fn write(d: &Detection, out: &Path) -> Result<(), String> {
    let put = |name: &str, body: String| {
        let at = out.join(name);
        std::fs::write(&at, body).map_err(|e| format!("{}: {e}", at.display()))
    };
    put("detection.txt", detection_table(d))?;
    let json = serde_json::json!({
        "faults": d.faults.iter().map(|(f, c)| serde_json::json!({
            "fault": f.name, "group": f.group, "what": f.what,
            "caught_by": c.iter().map(CaseResult::name).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "over_strict": d.over_strict.iter().map(CaseResult::name).collect::<Vec<_>>(),
    });
    put(
        "detection.json",
        serde_json::to_string_pretty(&json).map_err(|e| e.to_string())? + "\n",
    )?;
    let mut html = String::from(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<title>Mermaid judge: seeded faults</title>\n<style>body{font:14px/1.4 sans-serif;margin:2em}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:3px 8px;text-align:left}.bad{background:#fde8e8}</style>\n<h1>Seeded faults</h1>\n<table>\n<tr><th>Group</th><th>Fault</th><th>What it bends</th><th>Cases that catch it</th><th>First</th></tr>\n",
    );
    for (f, c) in &d.faults {
        let _ = writeln!(
            html,
            "<tr{}><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            if c.is_empty() { " class=\"bad\"" } else { "" },
            f.group,
            f.name,
            crate::report::escape(f.what),
            c.len(),
            crate::report::escape(
                &c.first()
                    .map_or_else(|| "missed".to_owned(), CaseResult::name)
            )
        );
    }
    html.push_str("</table>\n");
    put("detection.html", html)
}
