//! Round trip of every `.drawio` file in the corpus tiers present on disk.
//! `corpus/external` is fetched by `scripts/fetch-external-corpus.sh` and is not in
//! the repository, so that tier is empty on CI.

mod common;

use std::collections::BTreeMap;

#[test]
fn every_corpus_file_round_trips() {
    let root = common::workspace_root().join("corpus");
    let mut tiers: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut failures = Vec::new();
    for tier in ["unit", "feature", "real", "judge", "external", "private"] {
        for path in common::drawio_files(&root.join(tier)) {
            let name = path.strip_prefix(&root).unwrap().display().to_string();
            let entry = tiers.entry(tier.to_owned()).or_default();
            entry.0 += 1;
            let result = std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read: {e}"))
                .and_then(|text| common::check_round_trip(&text));
            match result {
                Ok(()) => entry.1 += 1,
                Err(e) => failures.push(format!("{name}: {e}")),
            }
        }
    }
    for (tier, (files, ok)) in &tiers {
        println!("round trip {tier}: {ok} of {files} files");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(
        tiers.values().map(|t| t.0).sum::<usize>() > 0,
        "no corpus files found"
    );
    assert!(
        failures.is_empty(),
        "{} file(s) do not round-trip",
        failures.len()
    );
}
