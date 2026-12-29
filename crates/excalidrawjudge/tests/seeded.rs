//! The judge judged: the stand-in without a fault passes every case, and every seeded
//! fault is caught by a case of its own area. A reduced share of the generated cases
//! is run here; the full run is `diagrove-excalidrawjudge run --seeded-faults`.

use diagrove_excalidrawjudge::seeded;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[test]
fn every_seeded_fault_is_caught_and_the_stand_in_passes() {
    let bin = Path::new(env!("CARGO_BIN_EXE_diagrove-excalidrawjudge"));
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/judge/excalidraw");
    let out = std::env::temp_dir().join(format!(
        "diagrove-excalidrawjudge-seeded-{}",
        std::process::id()
    ));
    let jobs = std::thread::available_parallelism().map_or(4, |n| n.get());
    // A longer limit than the judge's own: this may be an unoptimised build on a busy machine.
    let d = seeded::detect(
        bin,
        &corpus,
        &out,
        jobs,
        Duration::from_secs(60),
        true,
        true,
        None,
    )
    .expect("the seeded run completes");
    let _ = std::fs::remove_dir_all(&out);
    let missed: Vec<&str> = d.missed().iter().map(|f| f.name).collect();
    let strict: Vec<String> = d.over_strict.iter().map(|r| r.name()).collect();
    assert!(
        strict.is_empty(),
        "the stand-in without a fault fails: {strict:?}"
    );
    assert!(missed.is_empty(), "faults no case catches: {missed:?}");
    assert!(
        d.faults.len() >= 550,
        "only {} faults seeded",
        d.faults.len()
    );
}
