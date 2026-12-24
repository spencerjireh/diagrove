//! The judge judged, in `cargo test`: the reference stub with every guard
//! passes every case, and with any one seeded fault fails at least one case
//! of the group the fault is seeded for (docs/specs/12-evals.md, "Agent
//! API"). `diagrove-agentjudge run --seeded-faults` prints the full table.

use std::sync::Mutex;

use diagrove_agentjudge::judge::{Options, Outcome, ROWS};
use diagrove_agentjudge::seeded::{detect_one, stub_run};
use diagrove_agentjudge::stub::fault::{group, FAULTS};

fn opts(slow: bool) -> Options {
    Options {
        slow,
        rate_attempts: 400,
    }
}

#[test]
fn the_control_passes_every_case() {
    let run = stub_run(&[], None, &opts(true), false).expect("control run");
    let bad: Vec<String> = run
        .results
        .iter()
        .filter(|r| r.outcome != Outcome::Pass)
        .map(|r| {
            format!(
                "{} {}: {} {}",
                r.row,
                r.name,
                r.outcome.label(),
                r.outcome.reason()
            )
        })
        .collect();
    assert!(
        bad.is_empty(),
        "the control does not pass:\n{}",
        bad.join("\n")
    );
    for (row, _) in ROWS {
        assert!(
            run.results.iter().any(|r| r.row == *row),
            "no case in {row}"
        );
    }
}

#[test]
fn every_seeded_fault_is_caught() {
    for (row, _) in ROWS {
        assert!(
            FAULTS.iter().any(|(f, _, _)| group(*f) == *row),
            "no seeded fault for {row}"
        );
    }
    let queue = Mutex::new(FAULTS.to_vec());
    let missed = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let next = queue.lock().unwrap().pop();
                let Some((f, name, _)) = next else { break };
                let d = detect_one(f, None, &opts(true));
                if !d.caught() {
                    missed.lock().unwrap().push(format!(
                        "{name}: not caught by the cases of {} ({} ran){}",
                        d.group,
                        d.ran,
                        d.error.map(|e| format!(": {e}")).unwrap_or_default()
                    ));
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
