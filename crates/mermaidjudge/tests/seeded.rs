//! The judge judged, in `cargo test`: the reference stub passes every case, and with
//! any one seeded fault fails at least one case of the group the fault is seeded for.
//! `diagrove-mermaidjudge run --seeded-faults` runs every case of the group per fault
//! and writes the full table.

use diagrove_mermaidjudge::corpus::Corpus;
use diagrove_mermaidjudge::judge::{self, CaseResult, Outcome, AREAS};
use diagrove_mermaidjudge::seeded::{caught, stub_options};
use diagrove_mermaidjudge::structure::ErrorKind;
use diagrove_mermaidjudge::stub::fault::FAULTS;
use std::path::PathBuf;
use std::sync::Mutex;

const BIN: &str = env!("CARGO_BIN_EXE_diagrove-mermaidjudge");

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/judge/mermaid")
}

fn out(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("mermaidjudge")
        .join(name)
}

#[test]
fn the_control_passes_every_case() {
    let opts = stub_options(BIN.as_ref(), &corpus(), out("control"), None, 6);
    let run = judge::run(&opts).expect("the control runs");
    let fails: Vec<String> = run
        .results
        .iter()
        .filter_map(|r| match &r.outcome {
            Outcome::Fail(why) => Some(format!("{}: {why}", r.name())),
            Outcome::Pass => None,
        })
        // The stub is a debug build here and shares the machine with the other tests:
        // how fast it answers 1 MB says nothing about the judge. Its answers to those
        // sources are still judged; only running out of time is let through.
        // The same holds for the pages of a hundred large blocks (M4).
        .filter(|f| {
            !((f.starts_with("m3-large/") || f.starts_with("l-time/"))
                && f.contains("no answer within"))
        })
        .collect();
    assert!(fails.is_empty(), "the control fails:\n{}", fails.join("\n"));
    let loaded = Corpus::load(&corpus()).expect("the corpus loads");
    assert_eq!(run.results.len(), judge::cases(&loaded).len());
    for area in AREAS {
        assert!(
            run.results.iter().any(|r| r.area.key == area.key),
            "no case in {}",
            area.key
        );
    }
}

#[test]
fn every_seeded_fault_is_caught() {
    let queue = Mutex::new(FAULTS.iter().collect::<Vec<_>>());
    let missed = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let Some(fault) = queue.lock().unwrap().pop() else {
                    return;
                };
                let found: Vec<CaseResult> =
                    caught(BIN.as_ref(), &corpus(), out(fault.name), fault, true)
                        .unwrap_or_else(|e| panic!("{}: {e}", fault.name));
                match found.first() {
                    Some(case) => assert_eq!(case.area.group, fault.group),
                    None => missed.lock().unwrap().push(fault.name),
                }
            });
        }
    });
    let missed = missed.into_inner().unwrap();
    assert!(missed.is_empty(), "no case catches: {}", missed.join(", "));
}

#[test]
fn fault_names_are_unique_and_every_group_has_faults() {
    for (i, f) in FAULTS.iter().enumerate() {
        assert!(
            FAULTS[..i].iter().all(|g| g.name != f.name),
            "{} twice",
            f.name
        );
        assert!(["M1", "M2", "M3", "M4"].contains(&f.group));
    }
    for group in ["M1", "M2", "M3", "M4"] {
        assert!(FAULTS.iter().any(|f| f.group == group));
    }
}

/// The sources are what the task and the oracle say they are: enough of each kind,
/// every invalid one refused by upstream too, every unsupported one something
/// upstream has.
#[test]
fn the_corpus_agrees_with_upstream() {
    let c = Corpus::load(&corpus()).expect("the corpus loads");
    let count = |prefix: &str| {
        c.accepted
            .iter()
            .filter(|a| a.name.starts_with(prefix))
            .count()
    };
    assert!(count("fc-") >= 120, "{} flowcharts", count("fc-"));
    assert!(count("sq-") >= 80, "{} sequence diagrams", count("sq-"));
    let invalid = c
        .refused
        .iter()
        .filter(|r| r.expect.kind == ErrorKind::Parse)
        .count();
    assert!(invalid >= 40, "{invalid} invalid sources");
    for r in &c.refused {
        let up = c
            .upstream
            .get(&r.name)
            .unwrap_or_else(|| panic!("{}: not run through upstream", r.name));
        let lines = r.text.lines().count().max(1) as u64;
        assert!(
            r.expect.lines.iter().all(|&l| l >= 1 && l <= lines),
            "{}: a line outside the source",
            r.name
        );
        match r.expect.kind {
            ErrorKind::Parse => {
                assert!(up.refused, "{}: upstream accepts it", r.name);
                let line = up
                    .line
                    .unwrap_or_else(|| panic!("{}: upstream names no line", r.name));
                assert!(
                    r.expect.lines.contains(&line),
                    "{}: upstream names line {line}",
                    r.name
                );
            }
            ErrorKind::Unsupported => {
                assert!(up.kind.is_some(), "{}: upstream has no such type", r.name);
                if !r.name.starts_with("un-type-") {
                    assert!(!up.refused, "{}: upstream refuses it", r.name);
                }
            }
        }
    }
}
