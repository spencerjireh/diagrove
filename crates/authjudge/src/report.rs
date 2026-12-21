//! Reports: a text table per S row and per area, every case in `table.txt`,
//! `summary.json` and `report.html`, in the style of the other judges.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::{json, Value};

use crate::judge::{CaseResult, Outcome, Run, ROWS};

#[derive(Default, Clone, Copy)]
pub struct Tally {
    pub cases: usize,
    pub pass: usize,
    pub fail: usize,
    pub not_judged: usize,
}

impl Tally {
    fn add(&mut self, o: &Outcome) {
        self.cases += 1;
        match o {
            Outcome::Pass => self.pass += 1,
            Outcome::Fail(_) => self.fail += 1,
            Outcome::NotJudged(_) => self.not_judged += 1,
        }
    }
}

pub fn by_row(run: &Run) -> Vec<(&'static str, &'static str, Tally)> {
    ROWS.iter()
        .map(|(row, what)| {
            let mut t = Tally::default();
            for r in run.results.iter().filter(|r| r.row == *row) {
                t.add(&r.outcome);
            }
            (*row, *what, t)
        })
        .collect()
}

pub fn by_area(run: &Run) -> Vec<((&'static str, String), Tally)> {
    let mut m: BTreeMap<(&'static str, String), Tally> = BTreeMap::new();
    for r in &run.results {
        m.entry((r.row, r.area.clone()))
            .or_default()
            .add(&r.outcome);
    }
    m.into_iter().collect()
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

/// The per-row and per-area summary for standard output.
pub fn summary(run: &Run) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "server: {}", run.server);
    let _ = writeln!(
        out,
        "row  {:42} {:>6} {:>6} {:>6} {:>10}",
        "what is verified", "cases", "pass", "fail", "not judged"
    );
    for (row, what, t) in by_row(run) {
        let _ = writeln!(
            out,
            "{row:4} {what:42} {:>6} {:>6} {:>6} {:>10}",
            t.cases, t.pass, t.fail, t.not_judged
        );
    }
    out.push('\n');
    let _ = writeln!(
        out,
        "row  {:24} {:>6} {:>6} {:>6} {:>10}",
        "area", "cases", "pass", "fail", "not judged"
    );
    for ((row, area), t) in by_area(run) {
        let _ = writeln!(
            out,
            "{row:4} {area:24} {:>6} {:>6} {:>6} {:>10}",
            t.cases, t.pass, t.fail, t.not_judged
        );
    }
    let f = failures(run);
    let _ = writeln!(
        out,
        "\n{} of {} cases pass; {} fail; {} not judged (the contract does not say)",
        run.results
            .iter()
            .filter(|r| r.outcome == Outcome::Pass)
            .count(),
        run.results.len(),
        f.len(),
        run.results
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::NotJudged(_)))
            .count()
    );
    out
}

/// Every case, one line each.
pub fn table(run: &Run) -> String {
    let width = run
        .results
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(4)
        .max(4);
    let area = run
        .results
        .iter()
        .map(|r| r.area.len())
        .max()
        .unwrap_or(4)
        .max(4);
    let mut out = format!(
        "row  {:area$}  {:width$}  result      detail\n",
        "area", "case"
    );
    for r in &run.results {
        let _ = writeln!(
            out,
            "{:4} {:area$}  {:width$}  {:10}  {}",
            r.row,
            r.area,
            r.name,
            r.outcome.label(),
            r.outcome.reason()
        );
    }
    out
}

pub fn to_json(run: &Run) -> Value {
    let rows: serde_json::Map<String, Value> = by_row(run)
        .into_iter()
        .map(|(row, what, t)| {
            (
                row.to_owned(),
                json!({"what": what, "cases": t.cases, "pass": t.pass, "fail": t.fail, "not_judged": t.not_judged, "gate": "zero mismatches", "met": t.fail == 0 && t.cases > 0}),
            )
        })
        .collect();
    let areas: Vec<Value> = by_area(run)
        .into_iter()
        .map(|((row, area), t)| json!({"row": row, "area": area, "cases": t.cases, "pass": t.pass, "fail": t.fail, "not_judged": t.not_judged}))
        .collect();
    let list = |pred: fn(&Outcome) -> bool| -> Vec<Value> {
        run.results
            .iter()
            .filter(|r| pred(&r.outcome))
            .map(|r| json!({"row": r.row, "area": r.area, "case": r.name, "reason": r.outcome.reason(), "cites": r.cites}))
            .collect()
    };
    json!({
        "server": run.server,
        "cases": run.results.len(),
        "pass": run.results.iter().filter(|r| r.outcome == Outcome::Pass).count(),
        "fail": failures(run).len(),
        "not_judged": run.results.iter().filter(|r| matches!(r.outcome, Outcome::NotJudged(_))).count(),
        "rows": rows,
        "areas": areas,
        "failures": list(|o| matches!(o, Outcome::Fail(_))),
        "not_judged_cases": list(|o| matches!(o, Outcome::NotJudged(_))),
    })
}

const STYLE: &str = "body{font:14px/1.4 system-ui,sans-serif;margin:24px;color:#222}\n\
h1{font-size:20px}h2{font-size:16px;margin-top:28px}\n\
table{border-collapse:collapse;font-size:13px;margin:8px 0 16px}\n\
th,td{border:1px solid #ddd;padding:3px 8px;text-align:left;vertical-align:top}\n\
td.n{text-align:right}\n\
.pass{color:#1a7f37}.fail{color:#b42318;font-weight:600}.skip{color:#8a6100}\n\
code{font-size:12px}\n\
.note{color:#666;font-size:13px}\n";

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn class(o: &Outcome) -> &'static str {
    match o {
        Outcome::Pass => "pass",
        Outcome::Fail(_) => "fail",
        Outcome::NotJudged(_) => "skip",
    }
}

pub fn to_html(run: &Run, title: &str) -> String {
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{}</title>\n<style>\n{STYLE}</style></head><body>\n<h1>{}</h1>\n",
        escape(title),
        escape(title)
    );
    let _ = writeln!(
        out,
        "<p>Server: <code>{}</code>. {} cases; {} fail. Definitions: docs/specs/12-evals.md, \"Accounts and permissions\". Each S row's gate is zero mismatches.</p>",
        escape(&run.server),
        run.results.len(),
        failures(run).len()
    );
    out.push_str("<table><tr><th>Row</th><th>What is verified</th><th class=\"n\">Cases</th><th class=\"n\">Pass</th><th class=\"n\">Fail</th><th class=\"n\">Not judged</th></tr>\n");
    for (row, what, t) in by_row(run) {
        let _ = writeln!(
            out,
            "<tr><td>{row}</td><td>{what}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n {}\">{}</td><td class=\"n\">{}</td></tr>",
            t.cases,
            t.pass,
            if t.fail > 0 { "fail" } else { "" },
            t.fail,
            t.not_judged
        );
    }
    out.push_str("</table>\n<table><tr><th>Row</th><th>Area</th><th class=\"n\">Cases</th><th class=\"n\">Pass</th><th class=\"n\">Fail</th><th class=\"n\">Not judged</th></tr>\n");
    for ((row, area), t) in by_area(run) {
        let _ = writeln!(
            out,
            "<tr><td>{row}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            escape(&area),
            t.cases,
            t.pass,
            t.fail,
            t.not_judged
        );
    }
    out.push_str("</table>\n");
    let f = failures(run);
    if !f.is_empty() {
        out.push_str("<h2>Failing cases</h2>\n<table><tr><th>Row</th><th>Area</th><th>Case</th><th>What happened</th><th>08 says</th></tr>\n");
        for r in f {
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td class=\"fail\">{}</td><td class=\"note\">{}</td></tr>",
                r.row,
                escape(&r.area),
                escape(&r.name),
                escape(r.outcome.reason()),
                escape(&r.cites)
            );
        }
        out.push_str("</table>\n");
    }
    out.push_str("<h2>Every case</h2>\n<table><tr><th>Row</th><th>Area</th><th>Case</th><th>Result</th><th>Detail</th></tr>\n");
    for r in &run.results {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td><td title=\"{}\">{}</td><td class=\"{}\">{}</td><td>{}</td></tr>",
            r.row,
            escape(&r.area),
            escape(&r.cites),
            escape(&r.name),
            class(&r.outcome),
            r.outcome.label(),
            escape(r.outcome.reason())
        );
    }
    out.push_str("</table>\n</body></html>\n");
    out
}

pub fn write(run: &Run, out: &Path) -> io::Result<()> {
    fs::create_dir_all(out)?;
    fs::write(
        out.join("summary.json"),
        serde_json::to_string_pretty(&to_json(run)).unwrap_or_default() + "\n",
    )?;
    fs::write(
        out.join("report.html"),
        to_html(run, "Diagrove accounts and permissions report"),
    )?;
    fs::write(out.join("table.txt"), table(run))
}
