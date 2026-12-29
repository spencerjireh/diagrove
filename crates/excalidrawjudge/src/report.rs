//! `summary.json`, `table.txt` and `report.html`.

use crate::judge::{CaseResult, Outcome, AREAS};
use std::fmt::Write as _;
use std::path::Path;

/// The rows of 12-evals the judge covers.
pub const ROWS: [&str; 4] = ["X1", "X3", "X4", "X5"];

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Per area, in the order of `AREAS`: (passed, cases).
fn per_area(results: &[CaseResult]) -> Vec<(usize, usize)> {
    AREAS
        .iter()
        .map(|a| {
            let of: Vec<&CaseResult> = results.iter().filter(|r| r.area.key == a.key).collect();
            (of.iter().filter(|r| !r.failed()).count(), of.len())
        })
        .collect()
}

pub fn verdict(results: &[CaseResult]) -> String {
    format!(
        "{} of {} cases pass",
        results.iter().filter(|r| !r.failed()).count(),
        results.len()
    )
}

pub fn table(results: &[CaseResult]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<5}{:<13}{:<34}{:>6}{:>7}",
        "Row", "Area", "", "Pass", "Cases"
    );
    let counts = per_area(results);
    for group in ROWS {
        let (mut p, mut t) = (0, 0);
        for (a, (passed, total)) in AREAS.iter().zip(&counts) {
            if a.group != group {
                continue;
            }
            if *total > 0 {
                let _ = writeln!(
                    out,
                    "{:<5}{:<13}{:<34}{:>6}{:>7}",
                    group, a.key, a.title, passed, total
                );
            }
            p += passed;
            t += total;
        }
        if t > 0 {
            let _ = writeln!(out, "{:<5}{:<13}{:<34}{:>6}{:>7}", group, "all", "", p, t);
        }
    }
    let failures: Vec<&CaseResult> = results.iter().filter(|r| r.failed()).collect();
    if !failures.is_empty() {
        let _ = writeln!(out, "\nFailures:");
        for r in failures {
            if let Outcome::Fail(why) = &r.outcome {
                let _ = writeln!(out, "  {}: {why}", r.name());
            }
        }
    }
    let _ = writeln!(out, "\n{}", verdict(results));
    out
}

pub fn write(results: &[CaseResult], out: &Path, about: &str) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let put = |name: &str, body: String| {
        let at = out.join(name);
        std::fs::write(&at, body).map_err(|e| format!("{}: {e}", at.display()))
    };
    let counts = per_area(results);
    let group = |g: &str| {
        let of: Vec<&CaseResult> = results.iter().filter(|r| r.area.group == g).collect();
        serde_json::json!({"passed": of.iter().filter(|r| !r.failed()).count(), "cases": of.len()})
    };
    let passed = results.iter().filter(|r| !r.failed()).count();
    let json = serde_json::json!({
        "about": about,
        "cases": results.len(),
        "passed": passed,
        "failed": results.len() - passed,
        "rows": ROWS.iter().map(|g| ((*g).to_owned(), group(g))).collect::<serde_json::Map<_, _>>(),
        "areas": AREAS.iter().zip(&counts).map(|(a, (p, t))| serde_json::json!({
            "area": a.key, "row": a.group, "title": a.title, "cites": a.cite, "passed": p, "cases": t,
        })).collect::<Vec<_>>(),
        "failures": results.iter().filter_map(|r| match &r.outcome {
            Outcome::Fail(why) => Some(serde_json::json!({
                "case": r.name(), "row": r.area.group, "cites": r.area.cite, "why": why,
                "files": r.dir.display().to_string(),
            })),
            Outcome::Pass => None,
        }).collect::<Vec<_>>(),
    });
    put(
        "summary.json",
        serde_json::to_string_pretty(&json).map_err(|e| e.to_string())? + "\n",
    )?;
    put("table.txt", table(results))?;
    let mut html = String::from(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<title>Excalidraw judge</title>\n<style>body{font:14px/1.4 sans-serif;margin:2em;max-width:1100px}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:3px 8px;text-align:left}td.n{text-align:right}.bad{background:#fde8e8}.case{border-top:1px solid #ccc;margin-top:1em;padding-top:.5em}.cite{color:#555}code{background:#f6f6f6}</style>\n",
    );
    let _ = write!(
        html,
        "<h1>Excalidraw judge</h1>\n<p>{}</p>\n<p><b>{}</b></p>\n<table>\n<tr><th>Row</th><th>Area</th><th>Pass</th><th>Cases</th><th>Checks</th></tr>\n",
        escape(about),
        verdict(results)
    );
    for (a, (p, t)) in AREAS.iter().zip(&counts) {
        if *t == 0 {
            continue;
        }
        let _ = writeln!(
            html,
            "<tr{}><td>{}</td><td>{} (<code>{}</code>)</td><td class=\"n\">{p}</td><td class=\"n\">{t}</td><td class=\"cite\">{}</td></tr>",
            if p < t { " class=\"bad\"" } else { "" },
            a.group,
            escape(a.title),
            a.key,
            escape(a.cite)
        );
    }
    html.push_str("</table>\n");
    let failures: Vec<&CaseResult> = results.iter().filter(|r| r.failed()).collect();
    if !failures.is_empty() {
        let _ = writeln!(html, "<h2>Failures ({})</h2>", failures.len());
    }
    for r in failures {
        if let Outcome::Fail(why) = &r.outcome {
            let _ = writeln!(
                html,
                "<div class=\"case\"><h3>{}</h3>\n<p>{}</p>\n<p class=\"cite\">Checks: {}. Input and output: <code>{}</code></p></div>",
                escape(&r.name()),
                escape(why),
                escape(r.area.cite),
                escape(&r.dir.display().to_string())
            );
        }
    }
    put("report.html", html)
}
