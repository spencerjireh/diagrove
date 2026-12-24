//! The judge judged: the cases against the reference stub, once as the
//! control (every guard in place) and once per seeded fault (one guard
//! removed or one rule bent). The control must pass every case; every fault
//! must fail a case of the group it is seeded for.

use std::fmt::Write as _;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use diagrove_authjudge::idp::Providers;
use diagrove_authjudge::judge::Ctx as AuthCtx;
use diagrove_syncjudge::judge::{Ctx as SyncCtx, Options as SyncOptions};

use crate::judge::{self, Ctx, Options, Outcome, Run};
use crate::report::escape;
use crate::setup;
use crate::stub::fault::{self, Fault, FAULTS};
use crate::stub::Stub;

fn listen() -> Result<(TcpListener, u16), String> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| {
            let port = l.local_addr()?.port();
            Ok((l, port))
        })
        .map_err(|e| format!("cannot listen on a loopback port: {e}"))
}

/// The sync judge's context over an auth context: this judge uses its
/// helpers and socket client, none of its randomised runs.
pub fn sync_ctx(auth: AuthCtx) -> SyncCtx {
    SyncCtx::new(
        auth,
        None,
        SyncOptions {
            seed: 1,
            runs: 0,
            heavy: false,
            slow: false,
        },
    )
}

/// Runs the cases against a fresh stub with `faults` on.
pub fn stub_run(
    faults: &[Fault],
    filter: Option<&str>,
    opts: &Options,
    progress: bool,
) -> Result<Run, String> {
    let (stub_l, stub_port) = listen()?;
    let (oidc_l, oidc_port) = listen()?;
    let (github_l, github_port) = listen()?;
    let s = setup::generate(
        &format!("http://127.0.0.1:{stub_port}"),
        oidc_port,
        github_port,
    );
    let providers = Arc::new(Providers::serve(&s, oidc_l, github_l)?);
    let stub = Stub::serve(&s, stub_l, faults)?;
    let auth = AuthCtx::new(&s, providers, 1000)?;
    let ctx = Ctx::new(sync_ctx(auth), opts.clone());
    let run = judge::run(&ctx, filter, progress);
    stub.stop();
    let mut run = run?;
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

/// Whether a fault shows only in a real-time case.
pub fn needs_slow(f: Fault) -> bool {
    f == Fault::NoAgentLeave
}

pub struct Detection {
    pub fault: &'static str,
    pub group: &'static str,
    pub what: &'static str,
    pub caught_by: Vec<String>,
    pub ran: usize,
    pub error: Option<String>,
}

impl Detection {
    pub fn caught(&self) -> bool {
        !self.caught_by.is_empty()
    }
}

/// One fault against the cases of its group (or those matching `filter`).
pub fn detect_one(f: Fault, filter: Option<&str>, opts: &Options) -> Detection {
    let (name, what) = FAULTS
        .iter()
        .find(|(g, _, _)| *g == f)
        .map(|(_, n, w)| (*n, *w))
        .unwrap_or(("", ""));
    let group = fault::group(f);
    let opts = Options {
        slow: opts.slow && needs_slow(f),
        ..opts.clone()
    };
    match stub_run(&[f], Some(filter.unwrap_or(group)), &opts, false) {
        Ok(run) => Detection {
            fault: name,
            group,
            what,
            caught_by: run
                .results
                .iter()
                .filter(|r| matches!(r.outcome, Outcome::Fail(_)))
                .map(|r| r.name.clone())
                .collect(),
            ran: run.results.len(),
            error: None,
        },
        Err(e) => Detection {
            fault: name,
            group,
            what,
            caught_by: Vec::new(),
            ran: 0,
            error: Some(e),
        },
    }
}

/// Runs the control and every fault, `jobs` at a time.
pub fn detect(
    filter: Option<&str>,
    opts: &Options,
    jobs: usize,
) -> Result<(Run, Vec<Detection>), String> {
    let control = stub_run(&[], filter, opts, false)?;
    let queue: Mutex<Vec<Fault>> = Mutex::new(FAULTS.iter().rev().map(|(f, _, _)| *f).collect());
    let found: Mutex<Vec<Detection>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| loop {
                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
                let Some(f) = next else { break };
                let d = detect_one(f, filter, opts);
                eprintln!(
                    "  {}: {}",
                    d.fault,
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

pub fn table(control: &Run, rows: &[Detection]) -> String {
    let passing = control
        .results
        .iter()
        .filter(|r| !matches!(r.outcome, Outcome::Fail(_)))
        .count();
    let mut out = format!(
        "Control (the reference stub with every guard): {} of {} cases do not fail ({} not judged, {} skipped).\n\n\
         Seeded faults: each bends one rule and must fail at least one case of its group.\n",
        passing,
        control.results.len(),
        control.results.iter().filter(|r| matches!(r.outcome, Outcome::NotJudged(_))).count(),
        control.results.iter().filter(|r| matches!(r.outcome, Outcome::Skipped(_))).count()
    );
    let width = rows.iter().map(|r| r.fault.len()).max().unwrap_or(5).max(5);
    let _ = writeln!(
        out,
        "{:width$}  {:5}  {:>6}  first case that caught it",
        "fault", "group", "cases"
    );
    for d in rows {
        let first = d
            .caught_by
            .first()
            .map(String::as_str)
            .or(d.error.as_deref())
            .unwrap_or("MISSED");
        let _ = writeln!(
            out,
            "{:width$}  {:5}  {:>6}  {}",
            d.fault,
            d.group,
            d.caught_by.len(),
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
    for (row, _) in judge::ROWS {
        let of: Vec<_> = rows.iter().filter(|d| d.group == *row).collect();
        let _ = writeln!(
            out,
            "  {row}: {} of {} caught",
            of.iter().filter(|d| d.caught()).count(),
            of.len()
        );
    }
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
            "fault": d.fault, "group": d.group, "what": d.what, "caught": d.caught(),
            "cases_run": d.ran, "cases_failing": d.caught_by.len(),
            "caught_by": d.caught_by.iter().take(20).collect::<Vec<_>>(),
            "error": d.error,
        })).collect::<Vec<_>>(),
    })
}

pub fn to_html(control: &Run, rows: &[Detection]) -> String {
    let mut out = String::from("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Agent judge: seeded faults</title><style>body{font:14px/1.4 system-ui,sans-serif;margin:24px;color:#222}table{border-collapse:collapse;font-size:13px}th,td{border:1px solid #ddd;padding:3px 8px;text-align:left;vertical-align:top}td.n{text-align:right}.pass{color:#1a7f37}.fail{color:#b42318;font-weight:600}</style></head><body>\n<h1>Agent judge: seeded faults</h1>\n");
    let fails = control
        .results
        .iter()
        .filter(|r| matches!(r.outcome, Outcome::Fail(_)))
        .count();
    let _ = writeln!(
        out,
        "<p>Control: {} cases, <span class=\"{}\">{} failing</span>. Each fault below bends one rule in the reference stub and must fail at least one case of its group.</p>",
        control.results.len(),
        if fails == 0 { "pass" } else { "fail" },
        fails
    );
    out.push_str("<table><tr><th>Fault</th><th>Group</th><th>What it does</th><th class=\"n\">Cases failing</th><th>Examples</th></tr>\n");
    for d in rows {
        let ex: Vec<String> = d.caught_by.iter().take(3).map(|n| escape(n)).collect();
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td class=\"n {}\">{}</td><td>{}</td></tr>",
            d.fault,
            d.group,
            escape(d.what),
            if d.caught() { "pass" } else { "fail" },
            d.caught_by.len(),
            ex.join("<br>")
        );
    }
    out.push_str("</table></body></html>\n");
    out
}
