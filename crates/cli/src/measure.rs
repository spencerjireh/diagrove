//! Renders corpus files for measurement and gates a tier on the known-failures list.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use diagrove_parity::known::KnownFailures;
use diagrove_parity::{DiffOptions, PageRender, Rendered, Report, Status};
use diagrove_render::PngOptions;
use diagrove_text::Fonts;

/// Renders every page of `path`, with the label-only render the strict diff uses to
/// find text. A panic in the renderer is reported as that file's error, not the
/// run's.
pub fn render_file(fonts: &Fonts, path: &Path) -> Result<Vec<PageRender>, String> {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let import = crate::load(path)?;
        let pages = import.document.pages.iter().map(|p| {
            let scene = diagrove_scene::build_for_export(p, fonts);
            let result = diagrove_render::to_png(&scene, PngOptions::default())
                .map(|png| Rendered {
                    png,
                    notes: scene.notes.iter().map(|n| n.message.clone()).collect(),
                    labels: diagrove_render::to_png(&scene.labels_only(), PngOptions::default())
                        .ok(),
                })
                .map_err(|e| e.to_string());
            PageRender {
                name: p.name.clone(),
                result,
            }
        });
        Ok(pages.collect())
    }));
    match outcome {
        Ok(result) => result,
        Err(panic) => {
            let message = panic
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_owned());
            Err(format!("the renderer panicked: {message}"))
        }
    }
}

/// Measures every file under `corpus` and writes the tier's report, gallery and
/// summary into `out`.
pub fn run_tier(corpus: &Path, out: &Path) -> Result<Report, String> {
    let fonts = Fonts::bundled();
    diagrove_parity::run_pages(corpus, out, DiffOptions::default(), &|path| {
        render_file(&fonts, path)
    })
    .map_err(|e| format!("parity run failed: {e}"))
}

/// The tier a corpus directory stands for: its last path component.
pub fn tier_name(corpus: &Path) -> String {
    corpus
        .canonicalize()
        .ok()
        .as_deref()
        .unwrap_or(corpus)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn read_known(path: &Path) -> Result<KnownFailures, String> {
    if !path.exists() {
        return Ok(KnownFailures::default());
    }
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    KnownFailures::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Prints how a run compares with the known-failures list; true when the tier is
/// green (exactly the listed pages fail).
pub fn report_known(known: &KnownFailures, tier: &str, report: &Report) -> bool {
    let check = known.check(tier, report);
    for name in &check.regressions {
        println!("regression    {name}: fails and is not in the known-failures list");
    }
    for name in &check.fixed {
        println!("fixed         {name}: passes now; remove it from the known-failures list");
    }
    for name in &check.missing {
        println!("missing       {name}: listed as a known failure but not measured");
    }
    println!(
        "known failures: {} listed for tier {tier:?}, {} failing as expected, {} regression(s), {} fixed, {} missing",
        known.count(tier),
        check.expected,
        check.regressions.len(),
        check.fixed.len(),
        check.missing.len(),
    );
    check.ok()
}

pub fn failing(report: &Report) -> usize {
    report.count(&Status::Fail) + report.count(&Status::Error)
}
