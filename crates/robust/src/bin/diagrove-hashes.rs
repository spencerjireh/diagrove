//! Determinism check: hashes of the PNG and SVG output for every page of a corpus
//! directory, compared with a committed manifest.
//!
//!   diagrove-hashes check [CORPUS_DIR] [MANIFEST]   render twice, compare both runs
//!                                                  with each other and the manifest
//!   diagrove-hashes write [CORPUS_DIR] [MANIFEST]   regenerate the manifest
//!   diagrove-hashes print [CORPUS_DIR]              write the table to standard output
//!
//! Defaults: corpus/unit and eval/determinism/unit.tsv.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use diagrove_robust::hashes::{self, Entry};
use diagrove_text::Fonts;

fn compute(dir: &Path) -> Result<Vec<Entry>, String> {
    // A fresh font set per run, so nothing cached is shared between the two runs.
    hashes::compute(dir, &Fonts::bundled()).map_err(|e| format!("{}: {e}", dir.display()))
}

fn run() -> Result<ExitCode, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or_default();
    let corpus = PathBuf::from(args.get(1).map_or("corpus/unit", String::as_str));
    let manifest = PathBuf::from(
        args.get(2)
            .map_or("eval/determinism/unit.tsv", String::as_str),
    );
    match command {
        "print" => {
            print!("{}", hashes::to_tsv(&compute(&corpus)?));
            Ok(ExitCode::SUCCESS)
        }
        "write" => {
            let entries = compute(&corpus)?;
            if let Some(parent) = manifest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&manifest, hashes::to_tsv(&entries))
                .map_err(|e| format!("{}: {e}", manifest.display()))?;
            println!("wrote {} rows to {}", entries.len(), manifest.display());
            Ok(ExitCode::SUCCESS)
        }
        "check" => {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|e| format!("{}: {e}", manifest.display()))?;
            let expected = hashes::parse_tsv(&text)?;
            let first = compute(&corpus)?;
            let second = compute(&corpus)?;
            let mut failed = false;
            for line in hashes::diff(&first, &second) {
                failed = true;
                println!("not repeatable: {line}");
            }
            for line in hashes::diff(&expected, &first) {
                failed = true;
                println!("differs from manifest: {line}");
            }
            if failed {
                println!(
                    "determinism check FAILED for {} against {}",
                    corpus.display(),
                    manifest.display()
                );
                return Ok(ExitCode::from(1));
            }
            println!(
                "determinism check passed: {} pages, PNG and SVG identical across two runs and equal to {}",
                first.len(),
                manifest.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        _ => Err("usage: diagrove-hashes <check|write|print> [CORPUS_DIR] [MANIFEST]".to_owned()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}
