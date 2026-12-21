# Fuzzing

cargo-fuzz targets for the parsers and the render pipeline. This directory is its own
workspace because libFuzzer needs a nightly toolchain; the main workspace stays on
stable and covers the same ground more briefly with the property tests in
`crates/robust/tests/robustness.rs`, which run in `cargo test`.

```bash
rustup toolchain install nightly
cargo install cargo-fuzz
scripts/fuzz.sh pipeline_cells 600
```

| Target | Input | Checks |
|---|---|---|
| `import` | Arbitrary bytes as a `.drawio` file | Import returns, never panics or hangs |
| `import_compressed` | Bytes used as the page XML, then URL-encoded, deflated and base64-encoded by the harness (with variants that damage the wrapping) | The compressed-page path of import |
| `style` | Arbitrary text as a style string | Parse then print reproduces the input; no getter panics; `set` keeps the string consistent |
| `pipeline` | Arbitrary bytes | Import, scene build, PNG (pages up to 512 pixels a side) and SVG; the PNG has the size `pixel_size` reported and no side exceeds `MAX_DIMENSION` |
| `pipeline_cells` | Bytes decoded by `diagrove_robust::synth::from_bytes` into a file that is always valid XML, with hostile ids, parents, terminals, numbers, styles and labels | The same pipeline checks; every execution reaches the scene builder |
| `roundtrip` | Bytes used as the file | `.drawio` export of whatever imports: byte-identical with the default options; under every option the export imports again and is a fixed point |
| `clipboard` | Text used as clipboard content | `clipboard::decode` never panics; accepted text gives unique new IDs and references only among the pasted cells; copying what was pasted and pasting again gives the same cells, plain and URL-encoded |

`scripts/fuzz.sh` seeds `fuzz/corpus/` from `corpus/unit` and `corpus/feature` (the
style target from every style string in them) and writes findings to
`fuzz/artifacts/<target>/`. Both directories are gitignored. A finding in
`pipeline_cells` is a list of bytes; the `hostile` example prints the file behind it:

```bash
cargo run -p diagrove-robust --example hostile -- "$(od -An -tu1 -v fuzz/artifacts/pipeline_cells/<file> | tr -s ' \n' ',')"
```

Every fix for a finding gets a named regression test next to the fixed code or in
`crates/robust/tests/robustness.rs`.

Not covered yet: the HTML label parser (tracker M1-23), which gets its own target when
it exists.
