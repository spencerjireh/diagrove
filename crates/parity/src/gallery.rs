//! A static page per tier for skimming by eye: draw.io's render on the left,
//! Diagrove's on the right, the strict diff overlay, the scores and the renderer's
//! own notes, worst page first (docs/specs/12-evals.md, "Gallery").

use std::fmt::Write as _;

use crate::report::{escape_html, CaseResult, Report, Status};

const STYLE: &str = "body{font:14px/1.4 system-ui,sans-serif;margin:24px;color:#222}\n\
h1{font-size:20px}\n\
.case{border-top:1px solid #ddd;padding:14px 0}\n\
.case h2{font-size:15px;margin:0 0 4px}\n\
.pass{color:#1a7f37}.fail,.error{color:#b42318}.no-reference{color:#8a6100}\n\
.where{font-weight:normal;color:#666}\n\
.scores{font-variant-numeric:tabular-nums;margin:2px 0}\n\
.scores b{display:inline-block;min-width:3.6em}\n\
.imgs{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:12px;align-items:start}\n\
figure{margin:0}figcaption{font-size:12px;color:#666}\n\
img{border:1px solid #ccc;background:#fff;max-width:100%;height:auto}\n\
ul{margin:4px 0 8px 18px;padding:0;font-size:13px}\n\
.legend{font-size:12px;color:#666}\n";

/// Worst first: pages that could not be measured, then by ascending score, with
/// failures ahead of passes at equal score.
fn order(cases: &mut [&CaseResult]) {
    let rank = |c: &CaseResult| match c.status {
        Status::Error => 0,
        Status::Fail => 1,
        Status::Pass => 2,
        Status::NoReference => 3,
    };
    cases.sort_by(|a, b| {
        let (ra, rb) = (rank(a), rank(b));
        // Errors lead and unmeasured pages trail; failures and passes interleave by
        // score so a low-scoring pass is still near the top.
        let group = |r: i32| match r {
            0 => 0,
            3 => 2,
            _ => 1,
        };
        group(ra)
            .cmp(&group(rb))
            .then(a.score.total_cmp(&b.score))
            .then(ra.cmp(&rb))
            .then_with(|| a.name.cmp(&b.name))
    });
}

pub fn to_gallery(report: &Report, tier: &str) -> String {
    let mut out = String::from("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">");
    let _ = write!(
        out,
        "<title>Diagrove gallery: {}</title>\n<style>\n{STYLE}</style></head><body>\n",
        escape_html(tier)
    );
    let _ = writeln!(
        out,
        "<h1>Gallery: {} tier</h1>\n<p>{} of {} measured pages pass the strict diff ({} passed the earlier tolerant diff). Mean score {}. {} error(s), {} page(s) without a reference.</p>",
        escape_html(tier),
        report.count(&Status::Pass),
        report.measured(),
        report.legacy_pass(),
        report
            .mean_score()
            .map_or("n/a".to_owned(), |s| format!("{s:.4}")),
        report.count(&Status::Error),
        report.count(&Status::NoReference),
    );
    out.push_str(
        "<p class=\"legend\">Sorted worst first. In the difference image, red marks non-text pixels that differ, orange a text region that differs, and a blue outline a text region that matches.</p>\n",
    );
    let mut cases: Vec<&CaseResult> = report.cases.iter().collect();
    order(&mut cases);
    for c in cases {
        let name = escape_html(&c.name);
        let mut place = escape_html(&c.file);
        if c.pages > 1 {
            let _ = write!(place, ", page {} of {}", c.page, c.pages);
        }
        if !c.page_name.is_empty() {
            let _ = write!(place, ", &quot;{}&quot;", escape_html(&c.page_name));
        }
        let _ = writeln!(
            out,
            "<div class=\"case\" id=\"{name}\"><h2>{name} <span class=\"{cls}\">{cls}</span> <span class=\"where\">{place}</span></h2>",
            cls = c.status.label()
        );
        if matches!(c.status, Status::Pass | Status::Fail) {
            let _ = writeln!(
                out,
                "<p class=\"scores\">score <b>{:.4}</b> shapes <b>{:.4}</b> text <b>{}</b> | {} differing non-text px, largest group {} | text regions differing: {} of {} | tolerant diff: {}</p>",
                c.score,
                c.shape_score,
                c.text_score.map_or("none".to_owned(), |s| format!("{s:.4}")),
                c.hard_pixels,
                c.strict_cluster,
                c.text_regions_failed,
                c.text_regions,
                if c.legacy_pass { "pass" } else { "fail" },
            );
        }
        if let Some(reason) = &c.reason {
            let _ = writeln!(out, "<p>{}</p>", escape_html(reason));
        }
        if !c.note_counts.is_empty() {
            out.push_str("<ul>");
            for (n, cells) in &c.note_counts {
                let _ = write!(out, "<li>{} ({cells} cell(s))</li>", escape_html(n));
            }
            out.push_str("</ul>\n");
        }
        if c.status != Status::Error {
            out.push_str("<div class=\"imgs\">");
            if c.status == Status::NoReference {
                out.push_str("<figure><figcaption>draw.io: no reference</figcaption></figure>");
            } else {
                let _ = write!(out, "<figure><img loading=\"lazy\" src=\"{name}.ref.png\" alt=\"draw.io reference\"><figcaption>draw.io</figcaption></figure>");
            }
            let _ = write!(out, "<figure><img loading=\"lazy\" src=\"{name}.ours.png\" alt=\"Diagrove\"><figcaption>Diagrove</figcaption></figure>");
            if c.status != Status::NoReference {
                let _ = write!(out, "<figure><img loading=\"lazy\" src=\"{name}.diff.png\" alt=\"difference\"><figcaption>difference</figcaption></figure>");
            }
            out.push_str("</div>\n");
        }
        out.push_str("</div>\n");
    }
    out.push_str("</body></html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(name: &str, status: Status, score: f64) -> CaseResult {
        CaseResult {
            name: name.into(),
            file: format!("{name}.drawio"),
            page: 1,
            pages: 1,
            page_name: String::new(),
            status,
            reason: None,
            legacy_pass: true,
            fraction: 0.0,
            largest_cluster: 0,
            score,
            shape_score: score,
            text_score: None,
            hard_pixels: 0,
            strict_cluster: 0,
            text_regions: 0,
            text_regions_failed: 0,
            notes: vec!["a <note>".into()],
            note_counts: vec![("a <note>".into(), 2)],
        }
    }

    #[test]
    fn worst_pages_come_first() {
        let report = Report {
            cases: vec![
                case("good", Status::Pass, 1.0),
                case("unmeasured", Status::NoReference, 0.0),
                case("bad", Status::Fail, 0.4),
                case("broken", Status::Error, 0.0),
                case("middling", Status::Fail, 0.9),
            ],
        };
        let html = to_gallery(&report, "unit");
        let at = |name: &str| html.find(&format!("id=\"{name}\"")).unwrap();
        assert!(at("broken") < at("bad"));
        assert!(at("bad") < at("middling"));
        assert!(at("middling") < at("good"));
        assert!(at("good") < at("unmeasured"));
        assert!(html.contains("a &lt;note&gt; (2 cell(s))"));
        assert!(html.contains("bad.ref.png") && html.contains("bad.diff.png"));
        assert!(!html.contains("unmeasured.ref.png"));
    }
}
