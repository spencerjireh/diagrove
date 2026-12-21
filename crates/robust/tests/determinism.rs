//! Determinism (docs/specs/11-testing-and-parity.md): rendering every file of
//! `corpus/unit` twice gives identical bytes, and the bytes are the ones recorded
//! in `eval/determinism/unit.tsv`.
//!
//! The manifest is the same on every platform. It was written on macOS (arm64);
//! this test is what verifies it on Linux in CI, and
//! `scripts/check-wasm-determinism.sh` verifies it for the WebAssembly build. If a
//! rendering change is intended, regenerate it with
//! `cargo run --release -p diagrove-robust --bin diagrove-hashes -- write` and review
//! the diff; do not regenerate it to make one platform pass.

use std::path::PathBuf;

use diagrove_robust::hashes;
use diagrove_text::Fonts;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn unit_corpus_renders_identically_twice_and_matches_the_manifest() {
    let corpus = repo().join("corpus/unit");
    // Separate font sets, so no cached state is shared between the two runs.
    let first = hashes::compute(&corpus, &Fonts::bundled()).unwrap();
    let second = hashes::compute(&corpus, &Fonts::bundled()).unwrap();
    assert!(first.len() >= 148, "only {} pages rendered", first.len());
    let unstable = hashes::diff(&first, &second);
    assert!(
        unstable.is_empty(),
        "output differs between two runs:\n{}",
        unstable.join("\n")
    );

    let manifest = std::fs::read_to_string(repo().join("eval/determinism/unit.tsv")).unwrap();
    let expected = hashes::parse_tsv(&manifest).unwrap();
    let changed = hashes::diff(&expected, &first);
    assert!(
        changed.is_empty(),
        "output differs from eval/determinism/unit.tsv on {} {} ({} differences). If the \
         change in rendering is intended, regenerate the manifest with `cargo run --release \
         -p diagrove-robust --bin diagrove-hashes -- write`.\n{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        changed.len(),
        changed
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn generated_diagrams_render_identically_twice() {
    for cells in [10, 300] {
        let text = diagrove_robust::synth::diagram(cells);
        let a = hashes::file_entries("gen", &text, &Fonts::bundled());
        let b = hashes::file_entries("gen", &text, &Fonts::bundled());
        assert_eq!(a, b);
        assert!(!a[0].png.starts_with("error"), "{}", a[0].png);
    }
}
