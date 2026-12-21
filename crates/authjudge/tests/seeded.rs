//! The judge judged, in `cargo test`: the reference stub with every guard
//! passes every case, and with any one guard removed fails at least one of
//! the cases named for that fault (docs/specs/12-evals.md, "Accounts and
//! permissions", seeded faults). `diagrove-authjudge run --seeded-faults`
//! runs every case per fault and prints the full detection table.

use std::sync::Mutex;

use diagrove_authjudge::judge::Outcome;
use diagrove_authjudge::seeded::stub_run;
use diagrove_authjudge::stub::fault::{caught_by, FAULTS};

#[test]
fn the_control_passes_every_case() {
    let run = stub_run(&[], None, 1000, false).expect("control run");
    let fails: Vec<String> = run
        .results
        .iter()
        .filter_map(|r| match &r.outcome {
            Outcome::Fail(why) => Some(format!("{} {}: {why}", r.row, r.name)),
            _ => None,
        })
        .collect();
    assert!(fails.is_empty(), "the control fails:\n{}", fails.join("\n"));
    assert!(
        run.results.len() > 900,
        "only {} cases ran",
        run.results.len()
    );
    for row in ["S1", "S2", "S3", "S4", "S5", "S6"] {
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
    let queue = Mutex::new(FAULTS.to_vec());
    let missed = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let next = queue.lock().unwrap().pop();
                let Some((f, name, _)) = next else { break };
                let filter = caught_by(f);
                match stub_run(&[f], Some(filter), 1000, false) {
                    Ok(run) => {
                        let ran = run.results.iter().filter(|r| r.area != "leaks").count();
                        let caught = run
                            .results
                            .iter()
                            .any(|r| matches!(r.outcome, Outcome::Fail(_)));
                        if ran == 0 || !caught {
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
    assert!(missed.is_empty(), "{}", missed.join("\n"));
}
