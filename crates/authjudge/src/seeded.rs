//! The judge judged: the suite against the reference stub, once as the control
//! (every guard in place) and once per seeded fault (one guard removed). The
//! control must pass every case; every fault must fail at least one.

use std::fmt::Write as _;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::idp::Providers;
use crate::judge::{self, Ctx, Outcome, Run};
use crate::report::escape;
use crate::setup::Setup;
use crate::stub::{fault, Fault, Stub, FAULTS};

/// A loopback listener on a port the system picks, held from here on: the
/// port is never let go between choosing it and serving on it, so parallel
/// runs cannot race for it (EV-32).
fn listen() -> Result<(TcpListener, u16), String> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| {
            let port = l.local_addr()?.port();
            Ok((l, port))
        })
        .map_err(|e| format!("cannot listen on a loopback port: {e}"))
}

/// Runs the suite against a fresh stub with `faults` on.
pub fn stub_run(
    faults: &[Fault],
    filter: Option<&str>,
    rate_attempts: u32,
    progress: bool,
) -> Result<Run, String> {
    let (stub_l, stub_port) = listen()?;
    let (oidc_l, oidc_port) = listen()?;
    let (github_l, github_port) = listen()?;
    let setup = Setup::generate(
        &format!("http://127.0.0.1:{stub_port}"),
        oidc_port,
        github_port,
    );
    let providers = Arc::new(Providers::serve(&setup, oidc_l, github_l)?);
    let running = Stub::serve(&setup, stub_l, faults)?;
    let ctx = Ctx::new(&setup, providers, rate_attempts)?;
    let stub = running.stub.clone();
    let log = move || Some(stub.log());
    let mut run = judge::run(&ctx, filter, Some(&log), progress)?;
    run.server = if faults.is_empty() {
        "reference stub (control)".to_owned()
    } else {
        format!(
            "reference stub with {}",
            faults
                .iter()
                .map(|f| fault::name(*f))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Ok(run)
}

pub struct Detection {
    pub fault: &'static str,
    pub what: &'static str,
    /// The cases that failed with this fault on, by row.
    pub caught_by: Vec<(String, String)>,
    pub error: Option<String>,
}

impl Detection {
    pub fn caught(&self) -> bool {
        !self.caught_by.is_empty()
    }
}

/// Runs the control and every fault, `jobs` at a time.
pub fn detect(
    filter: Option<&str>,
    rate_attempts: u32,
    jobs: usize,
) -> Result<(Run, Vec<Detection>), String> {
    let control = stub_run(&[], filter, rate_attempts, false)?;
    let control_fails: std::collections::BTreeSet<String> = control
        .results
        .iter()
        .filter(|r| matches!(r.outcome, Outcome::Fail(_)))
        .map(|r| r.name.clone())
        .collect();
    let queue: Mutex<Vec<(Fault, &'static str, &'static str)>> =
        Mutex::new(FAULTS.iter().rev().copied().collect());
    let found: Mutex<Vec<Detection>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| loop {
                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
                let Some((f, name, what)) = next else { break };
                let d = match stub_run(&[f], filter, rate_attempts, false) {
                    Ok(run) => Detection {
                        fault: name,
                        what,
                        caught_by: run
                            .results
                            .iter()
                            .filter(|r| matches!(r.outcome, Outcome::Fail(_)))
                            .filter(|r| !control_fails.contains(&r.name))
                            .map(|r| (r.row.to_owned(), r.name.clone()))
                            .collect(),
                        error: None,
                    },
                    Err(e) => Detection {
                        fault: name,
                        what,
                        caught_by: Vec::new(),
                        error: Some(e),
                    },
                };
                eprintln!(
                    "  {name}: {}",
                    if d.caught() {
                        format!("caught by {} case(s)", d.caught_by.len())
                    } else {
                        "NOT caught".to_owned()
                    }
                );
                found.lock().unwrap_or_else(|e| e.into_inner()).push(d);
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_else(|e| e.into_inner());
    let order = |n: &str| FAULTS.iter().position(|(_, m, _)| *m == n).unwrap_or(0);
    found.sort_by_key(|d| order(d.fault));
    Ok((control, found))
}

fn rows_of(d: &Detection) -> String {
    let mut rows: Vec<&str> = d.caught_by.iter().map(|(r, _)| r.as_str()).collect();
    rows.sort_unstable();
    rows.dedup();
    rows.join(" ")
}

/// The detection table, as `diagrove edits --seeded-faults` prints it.
pub fn table(control: &Run, rows: &[Detection]) -> String {
    let passing = control
        .results
        .iter()
        .filter(|r| !matches!(r.outcome, Outcome::Fail(_)))
        .count();
    let mut out = format!(
        "Control (the reference stub with every guard): {} of {} cases pass ({} not judged).\n\n\
         Seeded faults: each removes one guard and must fail at least one case.\n",
        passing,
        control.results.len(),
        control
            .results
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::NotJudged(_)))
            .count()
    );
    let width = rows.iter().map(|r| r.fault.len()).max().unwrap_or(5).max(5);
    let _ = writeln!(
        out,
        "{:width$}  {:>6}  {:12}  first case that caught it",
        "fault", "cases", "rows"
    );
    for d in rows {
        let first = d
            .caught_by
            .first()
            .map(|(_, n)| n.as_str())
            .or(d.error.as_deref())
            .unwrap_or("MISSED");
        let _ = writeln!(
            out,
            "{:width$}  {:>6}  {:12}  {}",
            d.fault,
            d.caught_by.len(),
            rows_of(d),
            first
        );
    }
    let missed = rows.iter().filter(|d| !d.caught()).count();
    let _ = writeln!(
        out,
        "\n{} of {} faults caught.",
        rows.len() - missed,
        rows.len()
    );
    out
}

pub fn to_json(control: &Run, rows: &[Detection]) -> Value {
    json!({
        "control": {
            "cases": control.results.len(),
            "fail": control.results.iter().filter(|r| matches!(r.outcome, Outcome::Fail(_))).count(),
            "not_judged": control.results.iter().filter(|r| matches!(r.outcome, Outcome::NotJudged(_))).count(),
        },
        "faults": rows.iter().map(|d| json!({
            "fault": d.fault, "what": d.what, "caught": d.caught(), "cases": d.caught_by.len(),
            "rows": rows_of(d), "caught_by": d.caught_by.iter().take(20).map(|(r, n)| json!({"row": r, "case": n})).collect::<Vec<_>>(),
            "error": d.error,
        })).collect::<Vec<_>>(),
    })
}

pub fn to_html(control: &Run, rows: &[Detection]) -> String {
    let mut out = String::from("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Accounts judge: seeded faults</title><style>body{font:14px/1.4 system-ui,sans-serif;margin:24px;color:#222}table{border-collapse:collapse;font-size:13px}th,td{border:1px solid #ddd;padding:3px 8px;text-align:left;vertical-align:top}td.n{text-align:right}.pass{color:#1a7f37}.fail{color:#b42318;font-weight:600}</style></head><body>\n<h1>Accounts judge: seeded faults</h1>\n");
    let fails = control
        .results
        .iter()
        .filter(|r| matches!(r.outcome, Outcome::Fail(_)))
        .count();
    let _ = writeln!(
        out,
        "<p>Control: {} cases, <span class=\"{}\">{} failing</span>. Each fault below removes one guard from the reference stub and must fail at least one case.</p>",
        control.results.len(),
        if fails == 0 { "pass" } else { "fail" },
        fails
    );
    out.push_str("<table><tr><th>Fault</th><th>What it removes</th><th class=\"n\">Cases failing</th><th>Rows</th><th>Examples</th></tr>\n");
    for d in rows {
        let ex: Vec<String> = d
            .caught_by
            .iter()
            .take(3)
            .map(|(r, n)| format!("{r}: {}", escape(n)))
            .collect();
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td><td class=\"n {}\">{}</td><td>{}</td><td>{}</td></tr>",
            d.fault,
            escape(d.what),
            if d.caught() { "pass" } else { "fail" },
            d.caught_by.len(),
            rows_of(d),
            ex.join("<br>")
        );
    }
    out.push_str("</table></body></html>\n");
    out
}
