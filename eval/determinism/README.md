# Determinism

`unit.tsv` records the SHA-256 of the PNG (scale 1, transparent background) and of the
SVG for every page of every file in `corpus/unit`. It is the expected output on every
platform: one manifest, not one per platform.

| Check | Command | Where it runs |
|---|---|---|
| Native: render twice, compare the two runs and the manifest | `cargo run --release -p diagrove-robust --bin diagrove-hashes -- check` | CI (Linux x86-64), and as a test in `cargo test` |
| WebAssembly: the same through the `diagrove-web` bindings in Node | `scripts/build-web.sh && node scripts/check-wasm-determinism.mjs` | CI |

Result on 2026-12-15, 148 pages:

| Platform | Result |
|---|---|
| macOS 27.2, arm64 (Apple M6), rustc 1.100.0 | manifest written here; two runs identical |
| Linux arm64 (Debian container, rustc 1.100.1) | identical to the manifest |
| Linux x86-64 (Debian container under emulation on the same Mac, rustc 1.100.1) | identical to the manifest |
| WebAssembly (`wasm32-unknown-unknown`, profile `web`, Node 26 / V8) | identical to the manifest |

Not verified: x86-64 on real hardware (the container ran under emulation; CI is the
first real run), Windows, and browsers other than through V8. WebAssembly arithmetic is
specified bit-exactly, so the engine should not matter, but only Node was run.

## When the check fails

A rendering change that is intended changes the hashes. Regenerate and review:

```bash
cargo run --release -p diagrove-robust --bin diagrove-hashes -- write
```

Do not regenerate to make one platform pass. If platforms disagree, that is a bug to
find: the usual suspects are floating-point functions whose results differ between
standard libraries (`sin`, `cos`, `powf`; `sqrt` and basic arithmetic are exact), and
anything that depends on iteration order of a hash map.

The manifest covers `corpus/unit` only. Files added to that directory need a row
(the check reports them as "not in the manifest").
