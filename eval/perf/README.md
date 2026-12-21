# Performance baseline

`baseline.json` is one run of `scripts/bench.sh`. It is a measurement, not a budget:
nothing compares against it automatically and no thresholds are set.

```bash
scripts/bench.sh                      # writes perf-out/result.json (gitignored)
scripts/bench.sh -o eval/perf/baseline.json   # to replace the baseline, on purpose
```

The input is `diagrove_robust::synth::diagram(cells)`: three fifths shapes on a grid
(rectangles, rounded rectangles, ellipses, rhombi, triangles, hexagons, cylinders,
parallelograms, text), each with a label, and two fifths edges between neighbouring
shapes in a mix of edge styles (orthogonal, straight, elbow, entity relation, segment),
some with labels and waypoints. Timings come from the criterion benches in
`crates/robust/benches/pipeline.rs`, each stage timed alone.

## Baseline of 2026-12-15

Machine: Apple M6, 12 logical cores, 16 GB, macOS 27.2.1, rustc 1.100.0, release
profile. Code at commit `6b2f8cd` (the file says the worktree was dirty: only
`TRACKER.md` was uncommitted). Other work was running on the machine; two earlier runs
agreed with these figures within 3 percent except `scene` at 1,000 cells, which read
5.2 ms and 6.5 ms under load.

Median time per stage:

| Stage | 100 cells | 1,000 cells | 5,000 cells | Per cell at 100 / 1,000 / 5,000 |
|---|---|---|---|---|
| Import | 62 µs | 0.60 ms | 3.17 ms | 0.62 / 0.60 / 0.63 µs |
| Scene build | 0.44 ms | 4.32 ms | 22.9 ms | 4.4 / 4.3 / 4.6 µs |
| PNG render | 16.5 ms | 163 ms | 768 ms | 165 / 163 / 154 µs |
| SVG output | 4.2 ms | 42.7 ms | 224 ms | 42 / 43 / 45 µs |

Image sizes: 1101 x 713, 3498 x 2188 and 7718 x 4956 pixels. PNG time follows pixel
count (about 20 ns per pixel), not cell count.

Peak memory for 5,000 cells (resident set size of one process, stages cumulative):

| Through stage | Peak RSS |
|---|---|
| Generate the input (1.1 MB of XML) | 3 MB |
| Import | 14 MB |
| Scene build | 107 MB |
| PNG render | 429 MB |
| SVG output (instead of PNG) | 135 MB |

WebAssembly bundle from `scripts/build-web.sh`: `diagrove_web_bg.wasm` 3,762,127 bytes
(1,537,059 gzipped), `diagrove_web.js` 15,048 bytes (3,659 gzipped). The bundled fonts
are inside the `.wasm` file.

## Reading it

- Nothing scales worse than linearly in the number of cells across 100 to 5,000.
- The scene for 5,000 cells takes about 93 MB, roughly 19 KB per cell. Labels are
  stored as glyph outlines, one path per label.
- SVG output costs ten times the scene build and writes 33 MB for the 5,000-cell
  diagram (6.6 KB per cell), again because text is written as outlines.
- PNG peak memory is about 2.8 times the pixel buffer (153 MB at 7718 x 4956).

Not measured: the WebAssembly build's speed, cold start (font parsing), files with
several pages, and real diagrams (the generated ones have short labels and no HTML).
