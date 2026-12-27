//! A reference implementation of `diagrove mermaid`, inside the judge and for the
//! judge only: enough of 06 ("Contract (M5, first round)", and in `live` the second
//! round's live blocks) to pass the judge's own cases, and the seeded faults that
//! each bend one rule (`fault.rs`). It was written from the contract; it shares no code with the product's parsers or layout.
//!
//! `export` is the fourth round's `to-mermaid`.
//!
//! `diagrove-mermaidjudge mermaid <file> [--structure] [-o out.drawio]` runs it; the
//! fault comes from the environment variable `DIAGROVE_MERMAIDJUDGE_FAULT`.

pub mod class;
pub mod er;
pub mod export;
pub mod fault;
pub mod flow;
pub mod flowlayout;
pub mod live;
pub mod page;
pub mod seq;
pub mod seqlayout;
pub mod source;
pub mod state;
pub mod third;
pub mod thirdlayout;

use crate::structure::{Diagram, ErrorBody, Refusal};
use diagrove_model::Document;
use diagrove_text::Fonts;
use fault::Faulty;
use source::{Kind, Refused};
use std::path::Path;

pub const FAULT_ENV: &str = "DIAGROVE_MERMAIDJUDGE_FAULT";

pub fn structure(source: &str, fault: Faulty) -> Result<Diagram, Refused> {
    let src = source::read(source, fault)?;
    match src.kind {
        Kind::Flowchart => flow::parse(&src, fault).map(Diagram::Flowchart),
        Kind::Sequence => seq::parse(&src, fault).map(Diagram::Sequence),
        Kind::Class => class::parse(&src, fault).map(Diagram::Class),
        Kind::State => state::parse(&src, fault).map(Diagram::State),
        Kind::Er => er::parse(&src, fault).map(Diagram::Er),
    }
}

/// The diagram as the text of a `.drawio` file.
pub fn render(diagram: &Diagram, fault: Faulty) -> String {
    let fonts = Fonts::bundled();
    let mut out = page::Out::default();
    match diagram {
        Diagram::Flowchart(f) => flowlayout::layout(f, &fonts, fault, &mut out),
        Diagram::Sequence(s) => seqlayout::layout(s, &fonts, fault, &mut out),
        Diagram::Class(c) => thirdlayout::class(c, &fonts, fault, &mut out),
        Diagram::State(s) => thirdlayout::state(s, &fonts, fault, &mut out),
        Diagram::Er(e) => thirdlayout::er(e, &fonts, fault, &mut out),
    }
    let mut first = out.page();
    if fault.on("not-deterministic") {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        first.name = format!("Page-{now}");
    }
    let mut pages = vec![first];
    if fault.on("two-pages") {
        pages.push(page::Out::default().page());
        pages[1].id = "second".to_owned();
        pages[1].name = "Page-2".to_owned();
    }
    diagrove_compat_drawio::export(&Document {
        pages,
        ..Document::default()
    })
}

/// The command: returns the exit status.
pub fn run(
    input: &Path,
    want_structure: bool,
    output: Option<&Path>,
    block: bool,
    fault: Faulty,
) -> i32 {
    if block {
        return run_block(input, output, fault);
    }
    if !want_structure && output.is_none() {
        eprintln!("nothing to do: give --output, --structure or both");
        return 1;
    }
    let source = match std::fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {}: {e}", input.display());
            return 1;
        }
    };
    if fault.on("exit-three-on-nul") && source.contains('\0') {
        return 3;
    }
    if fault.on("slow-when-large") && source.len() > 500_000 {
        std::thread::sleep(std::time::Duration::from_secs(8));
    }
    match structure(&source, fault) {
        Ok(d) => {
            if let Some(path) = output {
                if let Err(e) = std::fs::write(path, render(&d, fault)) {
                    eprintln!("cannot write {}: {e}", path.display());
                    return 1;
                }
            }
            if want_structure {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&d).unwrap_or_else(|_| "null".to_owned())
                );
            }
            0
        }
        Err(mut e) => {
            if fault.on("line-off-by-one") {
                e.line += 1;
            }
            if want_structure && !fault.on("error-not-on-stdout") {
                let body = Refusal {
                    error: ErrorBody {
                        kind: e.kind,
                        line: e.line as u64,
                        message: e.message.clone(),
                    },
                };
                let mut json = serde_json::to_value(&body).unwrap_or_default();
                if fault.on("error-extra-key") {
                    json["error"]["column"] = 1.into();
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json).unwrap_or_else(|_| "null".to_owned())
                );
            }
            if fault.on("stderr-no-line") {
                eprintln!("{}: {}", input.display(), e.message);
            } else {
                eprintln!("{}: line {}: {}", input.display(), e.line, e.message);
            }
            if fault.on("refused-writes-file") {
                if let Some(path) = output {
                    let _ = std::fs::write(path, "");
                }
            }
            if fault.on("refusal-exits-one") {
                1
            } else {
                2
            }
        }
    }
}

/// `mermaid <file> --block -o <out.drawio>`: a page with one live block (06, "File
/// form").
fn run_block(input: &Path, output: Option<&Path>, fault: Faulty) -> i32 {
    let Some(output) = output else {
        eprintln!("--block needs --output");
        return 1;
    };
    let source = match std::fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {}: {e}", input.display());
            return 1;
        }
    };
    match live::block(&source, output, fault) {
        Ok(status) => status,
        Err((line, message)) => {
            eprintln!("{}: line {line}: {message}", input.display());
            2
        }
    }
}
