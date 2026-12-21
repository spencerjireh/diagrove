//! The edited-document harness judged on known answers (docs/specs/12-evals.md, E6,
//! "Seeded faulty editors"): over the cases in `corpus/judge/edits`, an editor that
//! writes the expected file passes every case, and every seeded faulty editor is
//! flagged on every case it can be made on. The tolerances in `edits::judge` may
//! only change together with this suite.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use diagrove_parity::edits::{self, seeded};

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/judge/edits")
}

fn out(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "diagrove-edits-seeded-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// The operation names of `diagrove_replica::Op`, which the cases must cover.
const OPERATIONS: [&str; 25] = [
    "CreateElement",
    "DeleteElements",
    "Move",
    "Resize",
    "Rotate",
    "SetOffset",
    "SetStyle",
    "ReplaceStyle",
    "SetLabel",
    "SpliceLabel",
    "Reparent",
    "Reorder",
    "SetTerminal",
    "SetWaypoints",
    "Group",
    "Ungroup",
    "SetFlag",
    "SetProperty",
    "AddLayer",
    "RemoveLayer",
    "AddPage",
    "RemovePage",
    "RenamePage",
    "MovePage",
    "SetPageSettings",
];

#[test]
fn the_corpus_has_the_agreed_size_and_every_file_of_every_case() {
    let cases = edits::find(&corpus()).unwrap();
    assert!(
        cases.len() >= 150,
        "{} cases; at least 150 are specified",
        cases.len()
    );
    let rejected = cases.iter().filter(|c| c.rejected()).count();
    assert!(rejected >= 20, "{rejected} scripts that must be refused");
    for case in &cases {
        assert!(case.source.is_file(), "{}: no source", case.name);
        assert!(case.ops.is_file(), "{}: no script", case.name);
        match (&case.expected, case.rejected()) {
            (Some(expected), false) => {
                assert!(expected.is_file(), "{}: no expected file", case.name);
            }
            (None, true) => {}
            _ => panic!("{}: expected file and manifest disagree", case.name),
        }
    }
    // No file in the directory belongs to a case the manifest does not list.
    let names: BTreeSet<&str> = cases.iter().map(|c| c.name.as_str()).collect();
    for entry in fs::read_dir(corpus()).unwrap() {
        let file = entry.unwrap().file_name().to_string_lossy().into_owned();
        if file.starts_with('.') || file == "manifest.tsv" || file == "README.md" {
            continue;
        }
        let stem = file.split('.').next().unwrap();
        assert!(names.contains(stem), "{file} is not a case of manifest.tsv");
    }
}

#[test]
fn every_operation_is_covered_by_a_result_and_the_refusals_by_a_rejection() {
    let cases = edits::find(&corpus()).unwrap();
    let mut seen = BTreeSet::new();
    for case in cases.iter().filter(|c| !c.rejected()) {
        let script = fs::read_to_string(&case.ops).unwrap();
        for name in OPERATIONS {
            if script.contains(&format!("\"{name}\"")) {
                seen.insert(name);
            }
        }
    }
    let missing: Vec<&str> = OPERATIONS
        .into_iter()
        .filter(|n| !seen.contains(n))
        .collect();
    assert!(missing.is_empty(), "no result case uses {missing:?}");
}

#[test]
fn the_expected_file_passes_every_case() {
    let cases = edits::find(&corpus()).unwrap();
    let run = seeded::control(&cases, &out("control")).unwrap();
    let failing: Vec<&str> = run
        .cases
        .iter()
        .filter(|c| !c.clean())
        .map(|c| c.name.as_str())
        .collect();
    assert!(failing.is_empty(), "the control fails on {failing:?}");
    assert_eq!(run.cases.len(), cases.len());
}

#[test]
fn every_faulty_editor_is_flagged_on_every_case_it_applies_to() {
    let cases = edits::find(&corpus()).unwrap();
    let rows = seeded::detect(&cases, &out("faults")).unwrap();
    assert_eq!(rows.len(), seeded::FAULTS.len() + 1);
    for row in &rows {
        assert!(
            row.applies > 0,
            "{}: no case exercises this fault",
            row.name
        );
        assert!(
            row.missed.is_empty(),
            "{}: not flagged on {} of {} cases: {:?}",
            row.name,
            row.missed.len(),
            row.applies,
            row.missed
        );
    }
}
