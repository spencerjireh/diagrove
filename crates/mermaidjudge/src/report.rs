//! `summary.json`, `table.txt` and `report.html`, with a picture beside each failing
//! case that judged a written file.

use crate::drawn::{role_of, Drawn};
use crate::drive::Driver;
use crate::judge::{CaseResult, Outcome, AREAS};
use diagrove_model::ElementKind;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The judge's own drawing of a written file: each element's bounds with its role.
/// Used when `diagrove render` gives no picture (the stub has none).
fn schematic(d: &Drawn) -> String {
    let mut body = String::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for e in d.page.elements() {
        let Some(r) = d.bounds(e) else { continue };
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.right());
        y1 = y1.max(r.bottom());
        let role = escape(role_of(e).unwrap_or("(no role)"));
        if e.kind == ElementKind::Shape {
            let _ = write!(
                body,
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"none\" stroke=\"#2a5db0\"/><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9\" fill=\"#2a5db0\">{role}</text>",
                r.x, r.y, r.width, r.height, r.x + 2.0, r.y + 10.0
            );
        } else {
            let points: Vec<String> = match d.route(e) {
                Some(route) => route
                    .iter()
                    .map(|p| format!("{:.1},{:.1}", p.x, p.y))
                    .collect(),
                None => vec![
                    format!("{:.1},{:.1}", r.x, r.y),
                    format!("{:.1},{:.1}", r.right(), r.bottom()),
                ],
            };
            let _ = write!(
                body,
                "<polyline points=\"{}\" fill=\"none\" stroke=\"#b0452a\"/><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"8\" fill=\"#b0452a\">{role}</text>",
                points.join(" "),
                r.center().x,
                r.center().y - 2.0
            );
        }
    }
    if x0 > x1 {
        (x0, y0, x1, y1) = (0.0, 0.0, 100.0, 40.0);
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.1} {:.1} {:.1} {:.1}\" width=\"{:.0}\" height=\"{:.0}\" font-family=\"sans-serif\">{body}</svg>\n",
        x0 - 10.0,
        y0 - 10.0,
        x1 - x0 + 20.0,
        y1 - y0 + 20.0,
        x1 - x0 + 20.0,
        y1 - y0 + 20.0
    )
}

/// Gives each failing case that judged a file its picture: the implementation's own
/// rendering when `diagrove render` works, else the judge's schematic.
pub fn pictures(results: &mut [CaseResult], driver: &Driver, out: &Path) {
    let dir = out.join("pictures");
    let mut made: BTreeMap<String, Option<String>> = BTreeMap::new();
    for r in results.iter_mut().filter(|r| r.failed()) {
        let Some(file) = r.file.clone().filter(|f| f.exists()) else {
            continue;
        };
        let picture = made.entry(r.source.clone()).or_insert_with(|| {
            std::fs::create_dir_all(&dir).ok()?;
            let png = dir.join(format!("{}.png", r.source));
            if driver.render(&file, &png) {
                return Some(format!("pictures/{}.png", r.source));
            }
            let drawn = Drawn::read(&std::fs::read(&file).ok()?).ok()?;
            let svg = dir.join(format!("{}.svg", r.source));
            std::fs::write(&svg, schematic(&drawn)).ok()?;
            Some(format!("pictures/{}.svg", r.source))
        });
        r.picture = picture.clone();
    }
}

pub struct Summary {
    pub total: usize,
    pub passed: usize,
    /// Per area, in the order of `AREAS`: (key, passed, total).
    pub areas: Vec<(&'static str, usize, usize)>,
}

pub fn summarise(results: &[CaseResult]) -> Summary {
    let areas = AREAS
        .iter()
        .map(|a| {
            let of: Vec<&CaseResult> = results.iter().filter(|r| r.area.key == a.key).collect();
            (a.key, of.iter().filter(|r| !r.failed()).count(), of.len())
        })
        .collect();
    Summary {
        total: results.len(),
        passed: results.iter().filter(|r| !r.failed()).count(),
        areas,
    }
}

/// The final line of a run.
pub fn verdict(s: &Summary) -> String {
    format!("{} of {} cases pass", s.passed, s.total)
}

pub fn table(results: &[CaseResult]) -> String {
    let s = summarise(results);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<6}{:<48}{:>6}{:>7}",
        "Group", "Area", "Pass", "Cases"
    );
    for group in ["M1", "M2", "M3", "M4"] {
        let (mut p, mut t) = (0, 0);
        for a in AREAS.iter().filter(|a| a.group == group) {
            let (_, passed, total) = s
                .areas
                .iter()
                .find(|x| x.0 == a.key)
                .copied()
                .unwrap_or((a.key, 0, 0));
            if total > 0 {
                let _ = writeln!(out, "{:<6}{:<48}{:>6}{:>7}", group, a.title, passed, total);
            }
            p += passed;
            t += total;
        }
        let _ = writeln!(out, "{:<6}{:<48}{:>6}{:>7}", group, "all", p, t);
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
    let _ = writeln!(out, "\n{}", verdict(&s));
    out
}

pub fn write(results: &[CaseResult], out: &Path, corpus: &Path, about: &str) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let s = summarise(results);
    let put = |name: &str, body: String| {
        let at = out.join(name);
        std::fs::write(&at, body).map_err(|e| format!("{}: {e}", at.display()))
    };
    let group = |g: &str| {
        let of: Vec<&CaseResult> = results.iter().filter(|r| r.area.group == g).collect();
        serde_json::json!({"passed": of.iter().filter(|r| !r.failed()).count(), "cases": of.len()})
    };
    let json = serde_json::json!({
        "about": about,
        "cases": s.total,
        "passed": s.passed,
        "failed": s.total - s.passed,
        "groups": {"M1": group("M1"), "M2": group("M2"), "M3": group("M3"), "M4": group("M4")},
        "areas": AREAS.iter().zip(&s.areas).map(|(a, (_, p, t))| serde_json::json!({
            "area": a.key, "group": a.group, "title": a.title, "cites": a.cite, "passed": p, "cases": t,
        })).collect::<Vec<_>>(),
        "failures": results.iter().filter_map(|r| match &r.outcome {
            Outcome::Fail(why) => Some(serde_json::json!({
                "case": r.name(), "group": r.area.group, "cites": r.area.cite, "why": why, "picture": r.picture,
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
        "<!doctype html>\n<meta charset=\"utf-8\">\n<title>Mermaid judge</title>\n<style>body{font:14px/1.4 sans-serif;margin:2em;max-width:1100px}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:3px 8px;text-align:left}td.n{text-align:right}.bad{background:#fde8e8}.case{border-top:1px solid #ccc;margin-top:1.5em;padding-top:.5em}.pair{display:flex;gap:1.5em;align-items:flex-start}pre{background:#f6f6f6;padding:.6em;margin:0;overflow:auto;max-width:480px}img{max-width:560px;border:1px solid #ddd}.cite{color:#555}</style>\n",
    );
    let _ = write!(
        html,
        "<h1>Mermaid judge</h1>\n<p>{}</p>\n<p><b>{}</b></p>\n<table>\n<tr><th>Group</th><th>Area</th><th>Pass</th><th>Cases</th><th>Checks</th></tr>\n",
        escape(about),
        verdict(&s)
    );
    for (a, (_, p, t)) in AREAS.iter().zip(&s.areas) {
        if *t == 0 {
            continue;
        }
        let _ = writeln!(
            html,
            "<tr{}><td>{}</td><td>{}</td><td class=\"n\">{p}</td><td class=\"n\">{t}</td><td class=\"cite\">{}</td></tr>",
            if p < t { " class=\"bad\"" } else { "" },
            a.group,
            escape(a.title),
            escape(a.cite)
        );
    }
    html.push_str("</table>\n");
    let failures: Vec<&CaseResult> = results.iter().filter(|r| r.failed()).collect();
    if !failures.is_empty() {
        let _ = writeln!(html, "<h2>Failures ({})</h2>", failures.len());
    }
    for r in failures {
        let Outcome::Fail(why) = &r.outcome else {
            continue;
        };
        let _ = write!(
            html,
            "<div class=\"case\"><h3>{}</h3>\n<p>{}</p>\n<p class=\"cite\">Checks: {}</p>\n<div class=\"pair\">",
            escape(&r.name()),
            escape(why),
            escape(r.area.cite)
        );
        let named = r.source.split('@').next().unwrap_or_default();
        let source = ["flowchart", "sequence", "invalid", "unsupported", "live"]
            .iter()
            .find_map(|d| {
                std::fs::read_to_string(corpus.join(d).join(format!("{named}.mmd"))).ok()
            });
        if let Some(text) = source {
            let _ = write!(html, "<pre>{}</pre>", escape(&text));
        }
        if let Some(p) = &r.picture {
            let _ = write!(
                html,
                "<img src=\"{}\" alt=\"what was written for {}\">",
                escape(p),
                escape(&r.source)
            );
        }
        html.push_str("</div></div>\n");
    }
    put("report.html", html)
}
