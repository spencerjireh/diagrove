//! The judge judged: the stand-in passes every case, and with any one seeded fault
//! fails at least one case of the area the fault is seeded for.

use crate::drive::Driver;
use crate::fault::{self, Fault};
use crate::judge::{self, CaseResult, Options, Outcome};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// The judge's own binary, run as the stand-in.
pub fn options(
    bin: &Path,
    corpus: &Path,
    out: PathBuf,
    fault: Option<&Fault>,
    jobs: usize,
    limit: Duration,
    quick: bool,
) -> Options {
    Options {
        corpus: corpus.to_owned(),
        driver: Driver {
            bin: bin.to_owned(),
            fault: fault.map(|f| f.name.to_owned()),
            limit,
        },
        out,
        only: fault.map(|f| f.area.to_owned()),
        jobs,
        stop_at_failure: false,
        quick,
    }
}

type Found = (&'static Fault, Result<Vec<CaseResult>, String>);

pub struct Detection {
    /// Cases the stand-in without a fault fails: the judge is too strict there.
    pub over_strict: Vec<CaseResult>,
    pub control_cases: usize,
    /// Per fault, the cases of its area that catch it.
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

/// The control and every fault, each on the cases of its area. `first`: a fault's
/// run stops at the first case that catches it. `areas`: an area or a row (X1, X3,
/// X4, X5) to keep to.
#[allow(clippy::too_many_arguments)]
pub fn detect(
    bin: &Path,
    corpus: &Path,
    out: &Path,
    jobs: usize,
    limit: Duration,
    quick: bool,
    first: bool,
    areas: Option<&str>,
) -> Result<Detection, String> {
    let mut control_options = options(bin, corpus, out.join("control"), None, jobs, limit, quick);
    control_options.only = areas.map(str::to_owned);
    let control = judge::run(&control_options)?;
    crate::report::write(
        &control,
        &out.join("control"),
        "The stand-in without a fault.",
    )?;
    let control_cases = control.len();
    let over_strict = control.into_iter().filter(CaseResult::failed).collect();
    let seeded: Vec<&'static Fault> = fault::all()
        .filter(|f| areas.is_none_or(|a| judge::area_matches(f.area, a)))
        .collect();
    let queue = Mutex::new(seeded.iter().rev().copied().collect::<Vec<_>>());
    let found: Mutex<Vec<Found>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(|| loop {
                let Some(fault) = queue.lock().ok().and_then(|mut q| q.pop()) else {
                    return;
                };
                let dir = out.join("faults").join(fault.name);
                let mut opts = options(bin, corpus, dir.clone(), Some(fault), 1, limit, quick);
                // A fault that never returns costs the whole time limit per case it
                // touches, so the hostile-input area stops at the first catch.
                opts.stop_at_failure = first || fault.area.ends_with("robust");
                let r = judge::run(&opts)
                    .map(|r| r.into_iter().filter(CaseResult::failed).collect::<Vec<_>>());
                let _ = std::fs::remove_dir_all(&dir);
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
    let position = |f: &Fault| fault::all().position(|x| x.name == f.name).unwrap_or(0);
    faults.sort_by_key(|(f, _)| position(f));
    Ok(Detection {
        over_strict,
        control_cases,
        faults,
    })
}

pub fn table(d: &Detection) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<13}{:<34}{:>7}  First case that catches it",
        "Area", "Fault", "Caught"
    );
    for (fault, cases) in &d.faults {
        let first = cases
            .first()
            .map_or_else(|| "MISSED".to_owned(), CaseResult::name);
        let _ = writeln!(
            out,
            "{:<13}{:<34}{:>7}  {first}",
            fault.area,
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
        "\n{} faults seeded, {} caught, {} missed; the stand-in without a fault fails {} of {} cases",
        d.faults.len(),
        d.faults.len() - d.missed().len(),
        d.missed().len(),
        d.over_strict.len(),
        d.control_cases
    );
    out
}

pub fn write(d: &Detection, out: &Path) -> Result<(), String> {
    let put = |name: &str, body: String| {
        let at = out.join(name);
        std::fs::write(&at, body).map_err(|e| format!("{}: {e}", at.display()))
    };
    put("detection.txt", table(d))?;
    let json = serde_json::json!({
        "faults": d.faults.iter().map(|(f, c)| serde_json::json!({
            "fault": f.name, "area": f.area, "what": f.what, "caught": !c.is_empty(),
            "caught_by": c.len(), "first": c.first().map(CaseResult::name),
        })).collect::<Vec<_>>(),
        "missed": d.missed().iter().map(|f| f.name).collect::<Vec<_>>(),
        "over_strict": d.over_strict.iter().map(CaseResult::name).collect::<Vec<_>>(),
    });
    put(
        "detection.json",
        serde_json::to_string_pretty(&json).map_err(|e| e.to_string())? + "\n",
    )?;
    let mut html = String::from(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<title>Excalidraw judge: seeded faults</title>\n<style>body{font:14px/1.4 sans-serif;margin:2em}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:3px 8px;text-align:left}.bad{background:#fde8e8}</style>\n<h1>Seeded faults</h1>\n<table>\n<tr><th>Area</th><th>Fault</th><th>What it bends</th><th>Cases that catch it</th><th>First</th></tr>\n",
    );
    for (f, c) in &d.faults {
        let _ = writeln!(
            html,
            "<tr{}><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            if c.is_empty() { " class=\"bad\"" } else { "" },
            f.area,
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
