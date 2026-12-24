//! Reports of a run: a summary with the count of checks per group,
//! `summary.json`, `table.txt` and `report.html`.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde_json::{json, Value};

use crate::judge::{CaseResult, Outcome, Run, ROWS};

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn count(run: &Run, f: impl Fn(&Outcome) -> bool) -> usize {
    run.results.iter().filter(|r| f(&r.outcome)).count()
}

/// `N of M cases pass; F fail; U not judged` and a line per group.
pub fn summary(run: &Run) -> String {
    let pass = count(run, |o| matches!(o, Outcome::Pass));
    let fail = count(run, |o| matches!(o, Outcome::Fail(_)));
    let nj = count(run, |o| matches!(o, Outcome::NotJudged(_)));
    let skipped = count(run, |o| matches!(o, Outcome::Skipped(_)));
    let mut out = format!(
        "{pass} of {} cases pass; {fail} fail; {nj} not judged",
        run.results.len()
    );
    if skipped > 0 {
        let _ = write!(out, "; {skipped} skipped");
    }
    out.push('\n');
    for (row, title) in ROWS {
        let of: Vec<_> = run.results.iter().filter(|r| r.row == *row).collect();
        if of.is_empty() {
            continue;
        }
        let p = of.iter().filter(|r| r.outcome == Outcome::Pass).count();
        let f = of
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Fail(_)))
            .count();
        let _ = writeln!(
            out,
            "  {row:3} {title:22} {p:>3} pass {f:>3} fail of {:>3}",
            of.len()
        );
    }
    out
}

pub fn failures(run: &Run) -> Vec<&CaseResult> {
    run.results
        .iter()
        .filter(|r| matches!(r.outcome, Outcome::Fail(_)))
        .collect()
}

pub fn clean(run: &Run) -> bool {
    failures(run).is_empty()
}

pub fn to_json(run: &Run) -> Value {
    json!({
        "server": run.server,
        "cases": run.results.len(),
        "pass": count(run, |o| matches!(o, Outcome::Pass)),
        "fail": count(run, |o| matches!(o, Outcome::Fail(_))),
        "not_judged": count(run, |o| matches!(o, Outcome::NotJudged(_))),
        "skipped": count(run, |o| matches!(o, Outcome::Skipped(_))),
        "groups": ROWS.iter().map(|(row, title)| {
            let of: Vec<_> = run.results.iter().filter(|r| r.row == *row).collect();
            json!({
                "group": row, "title": title, "cases": of.len(),
                "pass": of.iter().filter(|r| r.outcome == Outcome::Pass).count(),
                "fail": of.iter().filter(|r| matches!(r.outcome, Outcome::Fail(_))).count(),
            })
        }).collect::<Vec<_>>(),
        "results": run.results.iter().map(|r| json!({
            "row": r.row, "area": r.area, "case": r.name, "cites": r.cites,
            "outcome": r.outcome.label(), "reason": r.outcome.reason(),
            "seconds": (r.seconds * 100.0).round() / 100.0,
        })).collect::<Vec<_>>(),
    })
}

pub fn table(run: &Run) -> String {
    let mut out = summary(run);
    out.push('\n');
    for r in &run.results {
        let _ = writeln!(
            out,
            "{:3} {:10} {:13} {}",
            r.row,
            r.outcome.label(),
            r.area,
            r.name
        );
        if !r.outcome.reason().is_empty() {
            let _ = writeln!(out, "                             {}", r.outcome.reason());
        }
    }
    out
}

pub fn to_html(run: &Run) -> String {
    let mut out = String::from("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Agent judge</title><style>body{font:14px/1.4 system-ui,sans-serif;margin:24px;color:#222}table{border-collapse:collapse;font-size:13px}th,td{border:1px solid #ddd;padding:3px 8px;text-align:left;vertical-align:top}.pass{color:#1a7f37}.fail{color:#b42318;font-weight:600}.skip{color:#777}</style></head><body>\n<h1>Agent judge (12-evals A2 and A3, groups G1 to G8)</h1>\n");
    let _ = writeln!(
        out,
        "<p>Server: {}</p><pre>{}</pre>",
        escape(&run.server),
        escape(&summary(run))
    );
    out.push_str("<table><tr><th>Group</th><th>Area</th><th>Case</th><th>Outcome</th><th>Why</th><th>Cites</th></tr>\n");
    for r in &run.results {
        let class = match r.outcome {
            Outcome::Pass => "pass",
            Outcome::Fail(_) => "fail",
            _ => "skip",
        };
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td class=\"{class}\">{}</td><td>{}</td><td>{}</td></tr>",
            r.row,
            escape(&r.area),
            escape(&r.name),
            r.outcome.label(),
            escape(r.outcome.reason()),
            escape(&r.cites)
        );
    }
    out.push_str("</table></body></html>\n");
    out
}

pub fn write(run: &Run, dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(
        dir.join("summary.json"),
        serde_json::to_string_pretty(&to_json(run)).unwrap_or_default() + "\n",
    )?;
    fs::write(dir.join("table.txt"), table(run))?;
    fs::write(dir.join("report.html"), to_html(run))
}
