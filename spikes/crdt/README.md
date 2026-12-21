# CRDT library spike (DM1)

Measurements behind the choice of CRDT library in `docs/specs/03-document-model.md`.
This is its own Cargo workspace, excluded from the main one, so its dependencies never
reach the product build or `cargo deny check` of the main workspace.

- `scenario/`: the shared workload: a 5,002-element diagram and deterministic edit
  streams.
- `loro/`, `yrs/`, `automerge/`: the same workload and probes (cycles, moves, undo,
  rich text) on each library. `RESULTS.txt` in each is the raw output of one run.
- `wasm-size/`: an empty `cdylib` that links one library by feature, to measure what it
  adds to a WebAssembly build.

```
cargo run --release -p spike-loro
cargo build -p wasm-size --target wasm32-unknown-unknown --profile web --features loro
```

Numbers are single runs on one machine. The WebAssembly modules were built and
measured, not run.
