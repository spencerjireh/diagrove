//! The interaction harness judged on known answers (docs/specs/12-evals.md,
//! "Pointer interactions against draw.io", "Seeded faulty editors"): over the
//! cases in `corpus/judge/interact`, an editor that writes the expected file
//! passes every case, an editor that copies its input passes only the cases
//! where draw.io changes nothing, and every seeded faulty editor is flagged on
//! every case it can be made on. The tolerances in `interact::TOLERANCE` may
//! only change together with this suite.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use diagrove_parity::interact::{self, seeded, CommandEditor, Options};

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/judge/interact")
}

fn out(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "diagrove-interact-seeded-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// The interaction areas the cases must cover, with the least number of cases
/// each must have.
const AREAS: [(&str, usize); 9] = [
    ("move", 30),
    ("resize", 20),
    ("rotate", 8),
    ("container", 12),
    ("edge-create", 15),
    ("edge-ends", 15),
    ("waypoints", 15),
    ("edge-label", 5),
    ("keys", 5),
];

#[test]
fn the_corpus_has_the_agreed_size_and_every_file_of_every_case() {
    let cases = interact::find(&corpus()).unwrap();
    assert!(
        cases.len() >= 150,
        "{} cases; at least 150 are specified",
        cases.len()
    );
    for case in &cases {
        assert!(case.source.is_file(), "{}: no source", case.name);
        assert!(case.script.is_file(), "{}: no script", case.name);
        assert!(case.expected.is_file(), "{}: no expected file", case.name);
    }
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
fn every_area_has_its_cases() {
    let cases = interact::find(&corpus()).unwrap();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for case in &cases {
        *counts.entry(case.area.as_str()).or_default() += 1;
    }
    for (area, least) in AREAS {
        let n = counts.get(area).copied().unwrap_or(0);
        assert!(n >= least, "{area}: {n} cases, at least {least} wanted");
    }
    let known: BTreeSet<&str> = AREAS.iter().map(|(a, _)| *a).collect();
    for area in counts.keys() {
        assert!(known.contains(area), "unknown area {area}");
    }
}

#[test]
fn every_script_keeps_to_the_contract() {
    // Not a JSON parser: the scripts are written one key per line by the
    // judge, so the event types and the top-level keys can be read as text.
    for case in interact::find(&corpus()).unwrap() {
        let script = fs::read_to_string(&case.script).unwrap();
        for key in ["\"viewport\"", "\"scale\"", "\"grid\"", "\"events\""] {
            assert!(script.contains(key), "{}: no {key}", case.name);
        }
        for line in script.lines() {
            if let Some(rest) = line.split("\"type\": \"").nth(1) {
                let kind = rest.split('"').next().unwrap();
                assert!(
                    ["down", "move", "up", "key", "select"].contains(&kind),
                    "{}: event type {kind}",
                    case.name
                );
            }
        }
        let source = fs::read_to_string(&case.source).unwrap();
        let grid = if script.contains("\"grid\": true") {
            "grid=\"1\""
        } else {
            "grid=\"0\""
        };
        assert!(
            source.contains(grid) && source.contains("gridSize=\"10\""),
            "{}: the file's grid must be the script's, with size 10",
            case.name
        );
    }
}

#[test]
fn the_expected_file_passes_every_case() {
    let cases = interact::find(&corpus()).unwrap();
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
fn a_copy_of_the_input_passes_only_where_draw_io_changes_nothing() {
    let cases = interact::find(&corpus()).unwrap();
    let editor = CommandEditor::parse("cp {in} {out}", Duration::from_secs(10)).unwrap();
    let options = Options {
        editor: &editor,
        reference: None,
    };
    let run = interact::run(&cases, &out("copy"), &options).unwrap();
    for c in &run.cases {
        assert_eq!(
            c.clean(),
            c.footprint == 0,
            "{}: a copy is clean exactly where the gesture changes nothing",
            c.name
        );
        assert!(!c.outside.failed(), "{}: a copy changes nothing", c.name);
    }
    // The cases where draw.io changes nothing (a drag within the click
    // tolerance, a cancelled gesture, a locked shape) are few on purpose.
    assert!(
        run.clean() * 10 <= cases.len(),
        "{} of {} cases pass for a copy",
        run.clean(),
        cases.len()
    );
}

#[test]
fn every_faulty_editor_is_flagged_on_every_case_it_applies_to() {
    let cases = interact::find(&corpus()).unwrap();
    let rows = seeded::detect(&cases, &out("faults")).unwrap();
    assert_eq!(rows.len(), seeded::FAULTS.len());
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
