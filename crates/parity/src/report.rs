//! Runs a corpus directory through a renderer and writes an HTML and JSON report.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::diff::{diff, DiffOptions};
use crate::strict::{strict_diff, StrictOptions, TextMask};

/// What the renderer under test produced for one page.
pub struct Rendered {
    pub png: Vec<u8>,
    /// Features the renderer knows it did not draw faithfully. A message may be
    /// repeated, once per affected cell; the report counts the repeats.
    pub notes: Vec<String>,
    /// A PNG of the page's label glyphs alone, the same size as `png`, on a
    /// transparent background. It tells the strict diff where text is; without it
    /// text is held to the rule for shapes.
    pub labels: Option<Vec<u8>>,
}

/// One page of a file, as handed back by the renderer under test.
pub struct PageRender {
    /// The page's name in the file, for the report.
    pub name: String,
    /// The render, or why this page could not be rendered.
    pub result: Result<Rendered, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail,
    /// The file could not be rendered or compared at all.
    Error,
    /// No reference render exists for this file.
    NoReference,
}

impl Status {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail => "fail",
            Status::Error => "error",
            Status::NoReference => "no-reference",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CaseResult {
    /// Unique name of the measured page: the file's path below the corpus directory
    /// without its extension, followed by `.pN` when the file has several pages.
    pub name: String,
    /// The file's path below the corpus directory.
    pub file: String,
    /// Page number within the file, from 1.
    pub page: usize,
    /// Number of pages in the file.
    pub pages: usize,
    /// The page's name in the file; empty when the file could not be read.
    pub page_name: String,
    /// Verdict of the strict diff (docs/specs/12-evals.md).
    pub status: Status,
    /// Why the strict diff failed the page, or why it could not be measured.
    pub reason: Option<String>,
    /// Whether the earlier tolerant diff ([`crate::diff::diff`]) passes the page.
    /// Kept so old and strict numbers can be reported side by side.
    pub legacy_pass: bool,
    /// Share of differing pixels under the tolerant diff.
    pub fraction: f64,
    /// Largest differing region under the tolerant diff.
    pub largest_cluster: usize,
    /// Strict similarity in `[0, 1]`; 0 for pages that could not be measured.
    pub score: f64,
    pub shape_score: f64,
    /// `None` when the page has no text regions.
    pub text_score: Option<f64>,
    /// Non-text pixels the strict diff counts as differing.
    pub hard_pixels: usize,
    /// Largest connected group of those pixels.
    pub strict_cluster: usize,
    pub text_regions: usize,
    pub text_regions_failed: usize,
    /// Distinct scene notes for this page, sorted.
    pub notes: Vec<String>,
    /// The same notes with the number of cells each one was raised for.
    pub note_counts: Vec<(String, usize)>,
}

/// One scene note summed over a corpus run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cause {
    pub note: String,
    /// Failing pages that raised the note.
    pub failing_pages: usize,
    /// All measured pages that raised the note.
    pub pages: usize,
    /// Cells the note was raised for, over all measured pages.
    pub cells: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub cases: Vec<CaseResult>,
}

impl Report {
    pub fn count(&self, status: &Status) -> usize {
        self.cases.iter().filter(|c| &c.status == status).count()
    }

    /// Pages the earlier tolerant diff passes.
    pub fn legacy_pass(&self) -> usize {
        self.cases.iter().filter(|c| c.legacy_pass).count()
    }

    /// Mean strict score over measured pages; pages that could not be rendered or
    /// compared count as 0. `None` when nothing was measured.
    pub fn mean_score(&self) -> Option<f64> {
        let measured = self.measured();
        if measured == 0 {
            return None;
        }
        let sum: f64 = self
            .cases
            .iter()
            .filter(|c| c.status != Status::NoReference)
            .map(|c| c.score)
            .sum();
        Some(sum / measured as f64)
    }

    /// Pages that have a reference render.
    pub fn measured(&self) -> usize {
        self.cases.len() - self.count(&Status::NoReference)
    }

    /// Number of distinct files the pages came from.
    pub fn files(&self) -> usize {
        let mut files: Vec<&str> = self.cases.iter().map(|c| c.file.as_str()).collect();
        files.sort_unstable();
        files.dedup();
        files.len()
    }

    /// Scene notes over all measured pages, most frequent on failing pages first.
    /// A note is what the renderer knows it left out, so on a failing page it is
    /// the likely cause; it is not proof, and a page can fail with no notes at all.
    pub fn causes(&self) -> Vec<Cause> {
        let mut causes: Vec<Cause> = Vec::new();
        for case in &self.cases {
            if case.status == Status::NoReference {
                continue;
            }
            for (note, cells) in &case.note_counts {
                let index = match causes.iter().position(|c| &c.note == note) {
                    Some(i) => i,
                    None => {
                        causes.push(Cause {
                            note: note.clone(),
                            failing_pages: 0,
                            pages: 0,
                            cells: 0,
                        });
                        causes.len() - 1
                    }
                };
                let cause = &mut causes[index];
                cause.pages += 1;
                cause.cells += cells;
                if case.status != Status::Pass {
                    cause.failing_pages += 1;
                }
            }
        }
        causes.sort_by(|a, b| {
            (b.failing_pages, b.pages, b.cells)
                .cmp(&(a.failing_pages, a.pages, a.cells))
                .then_with(|| a.note.cmp(&b.note))
        });
        causes
    }
}

/// Where the reference render of page `page` (from 1) of `file` lives: `X.ref.png`
/// for the first page and `X.pN.ref.png` for page N, beside `X.drawio`.
pub fn reference_path(file: &Path, page: usize) -> PathBuf {
    if page <= 1 {
        file.with_extension("ref.png")
    } else {
        file.with_extension(format!("p{page}.ref.png"))
    }
}

/// Sorts notes and collapses repeats into counts.
fn count_notes(mut notes: Vec<String>) -> Vec<(String, usize)> {
    notes.sort();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for note in notes {
        match counts.last_mut() {
            Some((last, n)) if *last == note => *n += 1,
            _ => counts.push((note, 1)),
        }
    }
    counts
}

/// A directory holding a file of this name is skipped when a tier above it is
/// measured. Naming the directory itself still measures it.
pub const NO_VIEWER_PARITY: &str = ".no-viewer-parity";

fn find_cases(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            // Files that judge something other than the viewer (the round-trip
            // files) are measured on their own, not as part of a tier.
            if path.join(NO_VIEWER_PARITY).exists() {
                continue;
            }
            find_cases(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "drawio") {
            out.push(path);
        }
    }
    Ok(())
}

/// Renders the first page of every `*.drawio` under `corpus` with `render` and
/// compares it to the sibling `*.ref.png`. See [`run_pages`] for files with several
/// pages.
pub fn run(
    corpus: &Path,
    out_dir: &Path,
    options: DiffOptions,
    render: &dyn Fn(&Path) -> Result<Rendered, String>,
) -> io::Result<Report> {
    run_pages(corpus, out_dir, options, &|path| {
        render(path).map(|rendered| {
            vec![PageRender {
                name: String::new(),
                result: Ok(rendered),
            }]
        })
    })
}

/// Renders every page of every `*.drawio` under `corpus` with `render`, compares
/// each page to its reference (see [`reference_path`]), and writes `report.html`,
/// `summary.json` and the images into `out_dir`. Every page is one case.
pub fn run_pages(
    corpus: &Path,
    out_dir: &Path,
    options: DiffOptions,
    render: &dyn Fn(&Path) -> Result<Vec<PageRender>, String>,
) -> io::Result<Report> {
    run_pages_with(corpus, out_dir, options, StrictOptions::default(), render)
}

/// [`run_pages`] with explicit strict thresholds. A page's status is the strict
/// verdict; the tolerant diff's verdict is kept in [`CaseResult::legacy_pass`].
/// Also writes `gallery.html` (see [`crate::gallery`]).
pub fn run_pages_with(
    corpus: &Path,
    out_dir: &Path,
    options: DiffOptions,
    strict: StrictOptions,
    render: &dyn Fn(&Path) -> Result<Vec<PageRender>, String>,
) -> io::Result<Report> {
    let mut files = Vec::new();
    find_cases(corpus, &mut files)?;
    fs::create_dir_all(out_dir)?;

    let mut report = Report::default();
    for file in files {
        let rel = file.strip_prefix(corpus).unwrap_or(&file);
        let rel_name = rel.to_string_lossy().replace('\\', "/");
        let stem = rel
            .with_extension("")
            .to_string_lossy()
            .replace(['/', '\\'], "__");
        let blank = |name: String, page: usize, pages: usize, page_name: String| CaseResult {
            name,
            file: rel_name.clone(),
            page,
            pages,
            page_name,
            status: Status::Error,
            reason: None,
            legacy_pass: false,
            fraction: 0.0,
            largest_cluster: 0,
            score: 0.0,
            shape_score: 0.0,
            text_score: None,
            hard_pixels: 0,
            strict_cluster: 0,
            text_regions: 0,
            text_regions_failed: 0,
            notes: Vec::new(),
            note_counts: Vec::new(),
        };

        let pages = match render(&file) {
            Ok(pages) if !pages.is_empty() => pages,
            Ok(_) => {
                let mut case = blank(stem.clone(), 1, 0, String::new());
                case.reason = Some("the file contains no pages".to_owned());
                report.cases.push(case);
                continue;
            }
            Err(e) => {
                let mut case = blank(stem.clone(), 1, 0, String::new());
                case.reason = Some(e);
                report.cases.push(case);
                continue;
            }
        };

        let count = pages.len();
        for (index, page) in pages.into_iter().enumerate() {
            let number = index + 1;
            let name = if count == 1 {
                stem.clone()
            } else {
                format!("{stem}.p{number}")
            };
            let mut case = blank(name.clone(), number, count, page.name);
            let rendered = match page.result {
                Ok(r) => r,
                Err(e) => {
                    case.reason = Some(e);
                    report.cases.push(case);
                    continue;
                }
            };
            case.note_counts = count_notes(rendered.notes);
            case.notes = case.note_counts.iter().map(|(n, _)| n.clone()).collect();
            fs::write(out_dir.join(format!("{name}.ours.png")), &rendered.png)?;

            let ref_path = reference_path(&file, number);
            if !ref_path.exists() {
                case.status = Status::NoReference;
                report.cases.push(case);
                continue;
            }
            fs::copy(&ref_path, out_dir.join(format!("{name}.ref.png")))?;

            let decode = |bytes: &[u8]| image::load_from_memory(bytes).map(|i| i.to_rgba8());
            let reference = match fs::read(&ref_path)
                .map_err(|e| e.to_string())
                .and_then(|b| decode(&b).map_err(|e| e.to_string()))
            {
                Ok(img) => img,
                Err(e) => {
                    case.reason = Some(format!("reference image unreadable: {e}"));
                    report.cases.push(case);
                    continue;
                }
            };
            let ours = match decode(&rendered.png) {
                Ok(img) => img,
                Err(e) => {
                    case.reason = Some(format!("our image unreadable: {e}"));
                    report.cases.push(case);
                    continue;
                }
            };

            if let Some(labels) = &rendered.labels {
                fs::write(out_dir.join(format!("{name}.labels.png")), labels)?;
            }
            let mask = rendered
                .labels
                .as_deref()
                .and_then(|bytes| decode(bytes).ok())
                .map(|labels| TextMask::from_label_render(&labels));
            let legacy = diff(&reference, &ours, options);
            let result = strict_diff(&reference, &ours, mask.as_ref(), strict);
            result
                .overlay
                .save(out_dir.join(format!("{name}.diff.png")))
                .map_err(|e| io::Error::other(e.to_string()))?;
            case.status = if result.pass {
                Status::Pass
            } else {
                Status::Fail
            };
            case.text_regions = result.text_regions.len();
            case.text_regions_failed = result.failed_text_regions();
            case.reason = result.reason;
            case.legacy_pass = legacy.pass;
            case.fraction = legacy.fraction;
            case.largest_cluster = legacy.largest_cluster;
            case.score = result.score;
            case.shape_score = result.shape_score;
            case.text_score = result.text_score;
            case.hard_pixels = result.hard_pixels;
            case.strict_cluster = result.largest_cluster;
            report.cases.push(case);
        }
    }

    fs::write(out_dir.join("summary.json"), to_json(&report))?;
    fs::write(out_dir.join("report.html"), to_html(&report))?;
    let title = corpus
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    fs::write(
        out_dir.join("gallery.html"),
        crate::gallery::to_gallery(&report, &title),
    )?;
    Ok(report)
}

pub(crate) fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn to_json(report: &Report) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{{\n  \"files\": {},\n  \"measured\": {},\n  \"legacy_pass\": {},\n  \"mean_score\": {},\n  \"pass\": {},\n  \"fail\": {},\n  \"error\": {},\n  \"no_reference\": {},\n  \"causes\": [",
        report.files(),
        report.measured(),
        report.legacy_pass(),
        report
            .mean_score()
            .map_or("null".to_owned(), |s| format!("{s:.6}")),
        report.count(&Status::Pass),
        report.count(&Status::Fail),
        report.count(&Status::Error),
        report.count(&Status::NoReference),
    );
    let causes = report.causes();
    for (i, c) in causes.iter().enumerate() {
        let _ = write!(
            out,
            "    {{\"note\": {}, \"failing_pages\": {}, \"pages\": {}, \"cells\": {}}}",
            json_string(&c.note),
            c.failing_pages,
            c.pages,
            c.cells,
        );
        out.push_str(if i + 1 < causes.len() { ",\n" } else { "\n" });
    }
    out.push_str("  ],\n  \"cases\": [\n");
    for (i, c) in report.cases.iter().enumerate() {
        let notes: Vec<String> = c.notes.iter().map(|n| json_string(n)).collect();
        let note_counts: Vec<String> = c
            .note_counts
            .iter()
            .map(|(n, cells)| format!("{{\"note\": {}, \"cells\": {cells}}}", json_string(n)))
            .collect();
        let _ = write!(
            out,
            "    {{\"name\": {}, \"file\": {}, \"page\": {}, \"pages\": {}, \"page_name\": {}, \"status\": {}, \"reason\": {}, \"legacy_pass\": {}, \"score\": {:.6}, \"shape_score\": {:.6}, \"text_score\": {}, \"hard_pixels\": {}, \"strict_cluster\": {}, \"text_regions\": {}, \"text_regions_failed\": {}, \"fraction\": {:.6}, \"largest_cluster\": {}, \"notes\": [{}], \"note_counts\": [{}]}}",
            json_string(&c.name),
            json_string(&c.file),
            c.page,
            c.pages,
            json_string(&c.page_name),
            json_string(c.status.label()),
            c.reason.as_deref().map_or("null".to_owned(), json_string),
            c.legacy_pass,
            c.score,
            c.shape_score,
            c.text_score.map_or("null".to_owned(), |s| format!("{s:.6}")),
            c.hard_pixels,
            c.strict_cluster,
            c.text_regions,
            c.text_regions_failed,
            c.fraction,
            c.largest_cluster,
            notes.join(", "),
            note_counts.join(", "),
        );
        out.push_str(if i + 1 < report.cases.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    out.push_str("  ]\n}\n");
    out
}

pub(crate) fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn to_html(report: &Report) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Diagrove parity report</title>\n<style>\nbody{font:14px/1.4 system-ui,sans-serif;margin:24px;color:#222}\nh1{font-size:20px}\n.case{border-top:1px solid #ddd;padding:12px 0}\n.case h2{font-size:15px;margin:0 0 6px}\n.pass{color:#1a7f37}.fail,.error{color:#b42318}.no-reference{color:#8a6100}\n.imgs{display:flex;gap:16px;flex-wrap:wrap;align-items:flex-start}\nfigure{margin:0}figcaption{font-size:12px;color:#666}\nimg{border:1px solid #ccc;background:#fff;max-width:100%}\nul{margin:4px 0 8px 18px;padding:0;font-size:13px}\ntable{border-collapse:collapse;font-size:13px;margin:8px 0 16px}\nth,td{border:1px solid #ddd;padding:3px 8px;text-align:left}\ntd.n{text-align:right}\n.where{font-weight:normal;color:#666}\n</style></head><body>\n",
    );
    let _ = writeln!(
        out,
        "<h1>Diagrove parity report</h1>\n<p>{} of {} measured pages pass. {} fail, {} errors, {} without a reference.</p>",
        report.count(&Status::Pass),
        report.measured(),
        report.count(&Status::Fail),
        report.count(&Status::Error),
        report.count(&Status::NoReference),
    );
    let _ = writeln!(
        out,
        "<p>{} page(s) in {} file(s).</p>",
        report.cases.len(),
        report.files()
    );
    let causes = report.causes();
    if !causes.is_empty() {
        out.push_str(
            "<h2>Known gaps by frequency</h2>\n<p>What the renderer reported it could not draw faithfully. On a failing page these are the likely causes; a page can also fail for a reason the renderer does not know about.</p>\n<table><tr><th>Known gap</th><th>Failing pages</th><th>All pages</th><th>Cells</th></tr>\n",
        );
        for c in &causes {
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
                escape_html(&c.note),
                c.failing_pages,
                c.pages,
                c.cells
            );
        }
        out.push_str("</table>\n");
    }
    // Failures first, then the rest in name order.
    let mut cases: Vec<&CaseResult> = report.cases.iter().collect();
    cases.sort_by_key(|c| (c.status == Status::Pass, c.name.clone()));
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
            "<div class=\"case\"><h2>{name} <span class=\"{cls}\">{cls}</span> <span class=\"where\">{place}</span></h2>",
            cls = c.status.label()
        );
        if let Some(reason) = &c.reason {
            let _ = writeln!(out, "<p>{}</p>", escape_html(reason));
        }
        if matches!(c.status, Status::Pass | Status::Fail) {
            let _ = writeln!(
                out,
                "<p>Strict score {:.4} (shapes {:.4}, text {}); {} differing non-text pixel(s), largest group {}; {} of {} text region(s) differ. Tolerant diff: {}, {:.3}% of pixels, largest region {} px.</p>",
                c.score,
                c.shape_score,
                c.text_score.map_or("none".to_owned(), |s| format!("{s:.4}")),
                c.hard_pixels,
                c.strict_cluster,
                c.text_regions_failed,
                c.text_regions,
                if c.legacy_pass { "pass" } else { "fail" },
                c.fraction * 100.0,
                c.largest_cluster
            );
        }
        if !c.note_counts.is_empty() {
            out.push_str("<p>Known gaps on this page (cells affected):</p><ul>");
            for (n, cells) in &c.note_counts {
                let _ = write!(out, "<li>{} ({cells})</li>", escape_html(n));
            }
            out.push_str("</ul>\n");
        } else if c.status == Status::Fail {
            out.push_str("<p>The renderer reported no known gaps on this page.</p>\n");
        }
        if c.status != Status::Error {
            out.push_str("<div class=\"imgs\">");
            if c.status != Status::NoReference {
                let _ = write!(out, "<figure><img src=\"{name}.ref.png\" alt=\"reference\"><figcaption>draw.io</figcaption></figure>");
            }
            let _ = write!(out, "<figure><img src=\"{name}.ours.png\" alt=\"ours\"><figcaption>Diagrove</figcaption></figure>");
            if c.status != Status::NoReference {
                let _ = write!(out, "<figure><img src=\"{name}.diff.png\" alt=\"difference\"><figcaption>difference</figcaption></figure>");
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

    #[test]
    fn json_escapes_strings() {
        assert_eq!(json_string("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
    }

    #[test]
    fn report_counts_and_serialises() {
        let case = |name: &str, status: Status| CaseResult {
            name: name.into(),
            file: format!("{name}.drawio"),
            page: 1,
            pages: 1,
            page_name: "Page-1".into(),
            status,
            reason: Some("<x>".into()),
            legacy_pass: true,
            fraction: 0.5,
            largest_cluster: 3,
            score: 0.75,
            shape_score: 0.5,
            text_score: Some(1.0),
            hard_pixels: 4,
            strict_cluster: 2,
            text_regions: 1,
            text_regions_failed: 0,
            notes: vec!["n".into()],
            note_counts: vec![("n".into(), 2)],
        };
        let report = Report {
            cases: vec![
                case("a", Status::Pass),
                case("b", Status::Fail),
                case("c", Status::NoReference),
            ],
        };
        assert_eq!(report.measured(), 2);
        let json = to_json(&report);
        assert!(json.contains("\"pass\": 1") && json.contains("\"no_reference\": 1"));
        let html = to_html(&report);
        assert!(html.contains("1 of 2 measured pages pass"));
        assert!(html.contains("&lt;x&gt;"));
        assert!(json.contains("\"page_name\": \"Page-1\""));
        // The note is on one failing page and one passing page; the page without
        // a reference is not counted.
        assert_eq!(
            report.causes(),
            vec![Cause {
                note: "n".into(),
                failing_pages: 1,
                pages: 2,
                cells: 4
            }]
        );
        assert!(json.contains("\"failing_pages\": 1"));
    }

    #[test]
    fn notes_are_counted() {
        let notes = vec!["b".to_owned(), "a".to_owned(), "b".to_owned()];
        assert_eq!(
            count_notes(notes),
            vec![("a".to_owned(), 1), ("b".to_owned(), 2)]
        );
    }

    #[test]
    fn reference_paths_per_page() {
        let file = Path::new("corpus/real/x.drawio");
        assert_eq!(reference_path(file, 1), Path::new("corpus/real/x.ref.png"));
        assert_eq!(
            reference_path(file, 3),
            Path::new("corpus/real/x.p3.ref.png")
        );
    }

    fn png(color: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba(color));
        let mut bytes = Vec::new();
        img.write_to(&mut io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn every_page_of_a_file_is_measured() {
        let dir = std::env::temp_dir().join(format!("diagrove-parity-test-{}", std::process::id()));
        let corpus = dir.join("corpus");
        let out = dir.join("out");
        fs::create_dir_all(&corpus).unwrap();
        fs::write(corpus.join("two.drawio"), "").unwrap();
        fs::write(corpus.join("two.ref.png"), png([255, 255, 255, 255])).unwrap();
        fs::write(corpus.join("two.p2.ref.png"), png([0, 0, 0, 255])).unwrap();
        fs::write(corpus.join("one.drawio"), "").unwrap();

        let render = |path: &Path| -> Result<Vec<PageRender>, String> {
            let page = |name: &str| PageRender {
                name: name.to_owned(),
                result: Ok(Rendered {
                    png: png([255, 255, 255, 255]),
                    notes: vec!["gap".to_owned(), "gap".to_owned()],
                    labels: None,
                }),
            };
            if path.file_name().unwrap() == "two.drawio" {
                Ok(vec![page("First"), page("Second")])
            } else {
                Ok(vec![page("Only")])
            }
        };
        let report = run_pages(&corpus, &out, DiffOptions::default(), &render).unwrap();
        let _ = fs::remove_dir_all(&dir);

        let names: Vec<&str> = report.cases.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["one", "two.p1", "two.p2"]);
        let statuses: Vec<&Status> = report.cases.iter().map(|c| &c.status).collect();
        assert_eq!(
            statuses,
            [&Status::NoReference, &Status::Pass, &Status::Fail]
        );
        assert_eq!(report.cases[2].page_name, "Second");
        assert_eq!(report.cases[2].page, 2);
        assert_eq!(report.cases[2].pages, 2);
        assert_eq!(report.cases[2].note_counts, [("gap".to_owned(), 2)]);
        assert_eq!(report.files(), 2);
        assert_eq!(report.causes()[0].failing_pages, 1);
    }
}
