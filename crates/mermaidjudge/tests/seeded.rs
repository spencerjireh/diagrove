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
            !((f.starts_with("m3-large/") || f.starts_with("l-time/") || f.starts_with("x-huge/"))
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
        assert!(["M1", "M2", "M3", "M4", "M5"].contains(&f.group));
    }
    for group in ["M1", "M2", "M3", "M4", "M5"] {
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
    assert!(count("cl-") >= 80, "{} class diagrams", count("cl-"));
    assert!(count("st-") >= 60, "{} state diagrams", count("st-"));
    assert!(count("er-") >= 50, "{} ER diagrams", count("er-"));
    // A source upstream cannot be the oracle of says why, and what upstream makes
    // of it is on record.
    for (name, why) in &c.contract_only {
        assert!(
            why.starts_with("06 \""),
            "{name}: no sentence of the contract"
        );
        let refused = c.refused.iter().any(|r| &r.name == name);
        assert!(
            refused || c.differences.contains_key(name),
            "{name}: what upstream makes of it is not recorded"
        );
    }
    let invalid = c
        .refused
        .iter()
        .filter(|r| r.expect.kind == ErrorKind::Parse)
        .count();
    assert!(invalid >= 40, "{invalid} invalid sources");
    for r in &c.refused {
        if c.contract_only.contains_key(&r.name) {
            // The contract refuses it in its own way; upstream's answer is recorded.
            assert!(c.upstream.contains_key(&r.name), "{}: not run", r.name);
            continue;
        }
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

/// `--only third` and `--only earlier` part the cases by what they are about: the
/// name rule agrees with the type of every source and with every bad-source case.
#[test]
fn the_third_round_is_told_by_name() {
    use diagrove_mermaidjudge::corpus::Kind;
    use diagrove_mermaidjudge::judge::{robust, third};
    let c = Corpus::load(&corpus()).expect("the corpus loads");
    let shared = AREAS.iter().find(|a| a.key == "l-tree").expect("an area");
    for a in &c.accepted {
        let is = matches!(a.kind, Kind::Class | Kind::State | Kind::Er);
        assert_eq!(third(shared, &a.name), is, "{}", a.name);
    }
    for r in &c.refused {
        let is = [Kind::Class, Kind::State, Kind::Er]
            .iter()
            .any(|k| r.name.contains(k.mark()));
        assert_eq!(third(shared, &r.name), is, "{}", r.name);
    }
    for r in robust::cases(&c) {
        assert_eq!(third(shared, &r.name), r.third, "{}/{}", r.area, r.name);
    }
    for s in &c.live {
        let is = ["class", "state", "er"]
            .iter()
            .any(|k| s.name[3..].starts_with(&format!("{k}-")));
        assert_eq!(third(shared, &s.name), is, "{}", s.name);
    }
}
