# diagrove-excalidrawjudge

The black-box judge for the Excalidraw import: rows X1 and X3 of
`docs/specs/12-evals.md` ("Excalidraw import"). It runs
`diagrove from-excalidraw <file> [-o <out.drawio>]` and judges what the command writes,
prints and exits with against `docs/specs/07-excalidraw.md`, "Contract (M6, first
round): import", the rulings of "Settled before integration (2026-12-28)" included.
Every case names the sentence it checks (`run --list-cases` prints them).

It was written from that section and Excalidraw's published file format alone. It
does not link against `diagrove-excalidraw` and was written without reading that
crate's implementation or the builder's branch. It reads the written `.drawio` file
with its own reader on `roxmltree` (`src/check.rs`), and reads input files with its
own reader (`src/input.rs`).

## How a case is judged

- Expected results come from the judge's own model of the contract (`src/model.rs`)
  and from hand-written cases whose expected cells and notes are written out by hand
  (`corpus/judge/excalidraw/hand/<area>.json`). `tests/hand.rs` holds the model to
  every hand-written case, so the two readings of the contract check each other.
- Scenes are generated in thousands by `src/gen.rs` (a seeded generator, one profile
  per area); nothing generated is stored.
- Ten files exported by the published Excalidraw package from the judge's own scenes
  (`corpus/judge/excalidraw/reference`, made by `scripts/reference/excalidraw`) are
  read as inputs: the SVG and PNG forms must give what Excalidraw's own JSON form of
  the same scene gives.
- A written file is compared cell by cell: ID, `excalidrawId`, `excalidrawSeed`,
  `link`, label, style as a set of tokens and keys, parent, geometry, points, source
  and target; then the notes on standard error, line by line and in order.
- Numbers must be written as the contract says. Where a value lies within 1e-6 of a
  rounding half after a sum or a turn, both neighbours are accepted; a half that is
  exact has one text.
- Left open by the contract and accepted either way: a group cell as a plain `mxCell`
  or as an `object` without `excalidrawId`; no background attribute or `none`; a
  geometry attribute that is zero may be absent; a missing `label` on the `object`
  wrapper (or `value` on a plain cell) or an empty one; the order of attributes.

## Areas

| Area | Row | What |
|---|---|---|
| `command` | X1 | Exit status, standard output or `-o`, messages, a missing file, one line per note |
| `forms` | X1 | PNG, SVG (payload versions 1 and 2) and JSON found by content; envelope, compression, limits (256 MiB, 128 levels), what is unreadable |
| `elements` | X1 | No id, deleted, duplicate id, unknown type, defaults, numbers above 1e9 |
| `shapes` | X1 | Rectangle, stickynote, ellipse, diamond, embeds; radius; geometry |
| `style` | X1 | Colours, fill style, dash keys, sketch keys, opacity, rotation, number form |
| `text` | X1 | Bound and standalone text, fonts, alignment, labels as HTML |
| `edges` | X1 | Points, turn, curved, arrowheads, bindings, line fill |
| `images` | X1 | Data URLs, what is left out, crop, scale |
| `frames` | X1 | Frames, groups, parents, relative geometry |
| `order` | X1 | Order of cells, IDs, attributes, page name and background |
| `notes` | X1 | Wording and order of notes |
| `holds` | X1 | Every element accounted for; `diagrove info` and `convert` accept the output; three forms, one result |
| `robust` | X3 | Cut, flipped and random input, bombs, depth, hostile scenes: exit 0 with a well-formed file or exit 1 with one line, within the time limit |

## Running it

```
cargo build --release -p diagrove-cli -p diagrove-excalidrawjudge
target/release/diagrove-excalidrawjudge run --diagrove target/release/diagrove --out <dir> --jobs 8
```

`--only <area>` runs one area, `--quick` an eighth of the generated cases,
`--time-limit <seconds>` changes the limit per command (10 seconds by default; a
command that does not end in that time fails its case). The run writes
`summary.json`, `table.txt` and `report.html` to `--out`, and keeps the input, output
and messages of each failing case there. The exit status is 0 when every case passes.

## The judge judged

The crate holds a stand-in for `diagrove` (`from-excalidraw`, `info` and `convert`
subcommands of the judge's own binary) that implements the contract through the same
model, and that takes one seeded fault at a time (`--stub --fault <name>`;
`--list-faults` prints them).

```
target/release/diagrove-excalidrawjudge run --stub --out <dir> --jobs 8
target/release/diagrove-excalidrawjudge run --seeded-faults --out <dir> --jobs 8
```

The first must pass every case. The second runs each fault against the cases of its
own area and writes `detection.txt`, `detection.json` and `detection.html`: every
fault must be caught. `cargo test -p diagrove-excalidrawjudge` runs both on a reduced
share of the generated cases, and the hand-written cases against the model.

Because the stand-in and the expectations share the model, the seeded run shows that
the cases would see a fault, not that the model reads the contract rightly. The
hand-written cases and the reference files are the check on the model.
