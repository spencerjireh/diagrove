//! The judge judged, in `cargo test`: the reference stub with every guard
//! passes every case, and with any one guard removed fails at least one of
//! the cases named for that fault (docs/specs/12-evals.md, "Collaborative
//! editor with server", seeded faults). `diagrove-syncjudge run
//! --seeded-faults` runs every case per fault and prints the full table.

use std::sync::Mutex;

use diagrove_syncjudge::judge::{Options, Outcome};
use diagrove_syncjudge::seeded::stub_run;
use diagrove_syncjudge::stub::fault::{caught_by, FAULTS};

fn opts(slow: bool) -> Options {
    Options {
        seed: 20_261_221,
        runs: 1,
        heavy: false,
        slow,
    }
}

/// The two tests take turns. The control's cases wait a few seconds for each
/// answer, and the control once failed a case in CI with "the live edit was not
/// acknowledged" (2026-12-21) while four fault runs shared the machine; most
/// likely it was starved, so it now runs alone.
static TURN: Mutex<()> = Mutex::new(());

#[test]
fn the_control_passes_every_case() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let run = stub_run(&[], None, &opts(false), false).expect("control run");
    let fails: Vec<String> = run
        .results
        .iter()
        .filter_map(|r| match &r.outcome {
            Outcome::Fail(why) => Some(format!("{} {}: {why}", r.row, r.name)),
            _ => None,
        })
        .collect();
    assert!(fails.is_empty(), "the control fails:\n{}", fails.join("\n"));
    for row in [
        "C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "C11", "C13",
    ] {
        assert!(
            run.results
                .iter()
                .any(|r| r.row == row && r.outcome == Outcome::Pass),
            "no passing case in {row}"
        );
    }
}

#[test]
fn every_seeded_fault_is_caught() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let queue = Mutex::new(FAULTS.to_vec());
    let missed = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let next = queue.lock().unwrap().pop();
                let Some((f, name, _)) = next else { break };
                let filter = caught_by(f);
                let slow = name == "no-hello-timeout";
                match stub_run(&[f], Some(filter), &opts(slow), false) {
                    Ok(run) => {
                        let ran = run.results.len();
                        let caught = run
                            .results
                            .iter()
                            .any(|r| matches!(r.outcome, Outcome::Fail(_)));
                        if filter.is_empty() || ran == 0 || !caught {
                            missed.lock().unwrap().push(format!(
                                "{name}: not caught by \"{filter}\" ({ran} cases ran)"
                            ));
                        }
                    }
                    Err(e) => missed.lock().unwrap().push(format!("{name}: {e}")),
                }
            });
        }
    });
    let missed = missed.into_inner().unwrap();
    assert!(
        missed.is_empty(),
        "seeded faults not caught:\n{}",
        missed.join("\n")
    );
}
