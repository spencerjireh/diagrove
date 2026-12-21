//! The round-trip harness judged on known answers (docs/specs/12-evals.md, "Seeded
//! losses"): over the judging files in `corpus/judge/roundtrip`, an identity
//! converter passes, every seeded loss is flagged on every file it applies to, and
//! every tolerated rewrite passes. Thresholds and the equivalence in
//! `roundtrip::xml` may only change together with this suite.

use std::fs;
use std::path::{Path, PathBuf};

use diagrove_parity::roundtrip::{self, seeded, FnConverter, Options};

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/judge/roundtrip")
}

fn out(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("diagrove-rt-seeded-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_corpus_has_the_agreed_size_and_a_manifest_row_per_file() {
    let files = roundtrip::find(&corpus()).unwrap();
    assert!(
        (80..=150).contains(&files.len()),
        "{} files; the tier is specified as 80 to 150",
        files.len()
    );
    let manifest = fs::read_to_string(corpus().join("manifest.tsv")).unwrap();
    let mut listed: Vec<&str> = manifest
        .lines()
        .skip(1)
        .filter_map(|l| l.split('\t').next())
        .collect();
    listed.sort_unstable();
    let mut present: Vec<String> = files
        .iter()
        .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    present.sort_unstable();
    assert_eq!(listed, present, "manifest.tsv and the directory disagree");
}

#[test]
fn identity_passes_every_file() {
    let dir = out("identity");
    let files = roundtrip::find(&corpus()).unwrap();
    let identity = FnConverter {
        name: "identity".to_owned(),
        function: |bytes: &[u8]| Ok(bytes.to_vec()),
    };
    let options = Options {
        converter: &identity,
        render: None,
        reference: None,
    };
    let run = roundtrip::run(&corpus(), &files, &dir, &options).unwrap();
    let failing: Vec<&str> = run
        .files
        .iter()
        .filter(|f| !f.clean())
        .map(|f| f.name.as_str())
        .collect();
    assert!(failing.is_empty(), "identity fails on {failing:?}");
    assert_eq!(run.tally("xml").pass, files.len());
    assert_eq!(run.tally("idempotent").pass, files.len());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn every_seeded_loss_is_flagged_on_every_file_it_applies_to() {
    let dir = out("losses");
    let files = roundtrip::find(&corpus()).unwrap();
    let rows =
        roundtrip::detect(&corpus(), &files, &dir, seeded::LOSSES, None, None, None).unwrap();
    for row in &rows {
        assert!(row.applies > 0, "{} applies to no file", row.name);
        assert!(
            row.missed.is_empty(),
            "{} is not flagged on {:?}",
            row.name,
            row.missed
        );
        assert_eq!(row.xml.fail, row.applies, "{}", row.name);
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn tolerated_rewrites_pass_on_every_file() {
    let dir = out("tolerated");
    let files = roundtrip::find(&corpus()).unwrap();
    let rows =
        roundtrip::detect(&corpus(), &files, &dir, seeded::TOLERATED, None, None, None).unwrap();
    for row in &rows {
        assert!(row.applies > 0, "{} applies to no file", row.name);
        assert_eq!(row.xml.fail, 0, "{} is flagged", row.name);
    }
    let _ = fs::remove_dir_all(dir);
}
