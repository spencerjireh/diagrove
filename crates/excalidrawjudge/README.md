# diagrove-excalidrawjudge

The black-box judge for the Excalidraw import (rows X1 and X3 of
`docs/specs/12-evals.md`, "Excalidraw import") and export (rows X4 and X5; see
"The export" below). For the import it runs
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

## The export (X4, X5)

`diagrove to-excalidraw <file> [--page <n>] [-o <out.excalidraw>]` is judged against
`docs/specs/07-excalidraw.md`, "Contract (M6, third round): export", with the
rulings of "Settled before integration (2026-12-30)", and "Contract (M6, fourth
round): shapes as images", which replaces rule 9, and its rulings 1 to 11 of
"Settled before integration (2026-12-30, fourth round)", by the same `run` command. The judge writes `.drawio` pages with its own writer and reader
(`src/xpage.rs`) and reads the scene with `serde_json` (`src/xcheck.rs`).

| Area | Row | What |
|---|---|---|
| `out-command` | X4 | `--page`, `-o` or standard output, exit status, one line on failure, the same bytes twice, compressed pages |
| `out-cells` | X4 | Which cell becomes which element: the nine rules for a shape, hidden cells, edges as arrow or line |
| `out-members` | X4 | Box, angle, colours, fill, stroke, roughness, opacity, roundness, seed, link, the fixed members |
| `out-text` | X4 | The text of a label, bound texts, the text of a line, text shapes, fonts, alignment, sizes |
| `out-edges` | X4 | Path, attached ends, arrowheads, bindings, `boundElements`, curved, straight routes |
| `out-images` | X4 | Data URLs, `files`, scale, what is not embedded |
| `out-drawn` | X4 | Shapes as images (fourth round): which shapes are drawn shapes, the picture, the image element and its `files` entry, notes, edges, groups, the same bytes twice |
| `out-groups` | X4 | `groupIds` nearest first, group cells, container shapes, frames and `frameId` |
| `out-order` | X4 | Order of elements, frames after their elements, ids and their suffixes, the scene's own members, number form |
| `out-notes` | X4 | Wording and order of notes |
| `out-holds` | X4 | Every cell gives one element, a group id or a `left out` line; references resolve; `from-excalidraw` accepts the output (judged without the model) |
| `out-robust` | X4 | Cut, flipped and random `.drawio` input, hostile pages: exit 0 with a scene or exit 1 with one line, within the time limit |
| `trip-scene` | X5 | A scene through `from-excalidraw` then `to-excalidraw`: the first round-trip rule |
| `trip-page` | X5 | A page through `to-excalidraw`, `from-excalidraw`, `to-excalidraw`: the second round-trip rule |
| `trip-drawn` | X5 | Pages of drawn shapes through `to-excalidraw`, `from-excalidraw`, `to-excalidraw`: the same id, box, angle and `files` entry, no `drawn as an image` note the second time; the import accepts the export |
| `trip-refs` | X5 | Unique ids, every reference resolves, and the import accepts the export, for pages and for imported scenes |

How an export case is judged:

- Expected scenes come from the judge's model of the export (`src/xmodel.rs`) and
  from hand-written cases (`corpus/judge/excalidraw/export/<area>.json`, expected
  elements written out by hand over the templates of `templates.json`). `tests/hand.rs`
  holds the model to them.
- Pages are generated by `src/xgen.rs`, one profile per area. A page on which the
  contract does not decide the result (see below) is not used as a case.
- The scene is compared element by element in order: every member the contract names
  must be there with its value; other members are ignored. The output's text is
  scanned for exponents, more than six decimals and `-0`. Then `files`, `appState`,
  and the notes line by line.
- Numbers: two decimals (`angle` six), both neighbours accepted within 1e-6 of a
  half. Boxes and path points are rounded before attached ends are computed
  (ruling 14).
- Round trips (`src/xtrip.rs`) follow rulings 16 and 17: from Excalidraw, elements by
  `id`, bound texts by `containerId`, boxes and points within 0.03, turned edges by
  their absolute points, groups as a partition; to Excalidraw, the two exports as
  sets by `id` without what ruling 17 leaves out.
- A drawn shape (fourth round) is held from the outside (`src/xpic.rs`); what its
  picture shows is not looked at. The element: every member the contract names;
  `x`, `y`, `width` and `height` are two-decimal numbers whose box contains the
  cell's box (each side within 0.01) and is at most 4096 wider or higher; with an
  `angle` other than 0 the box is centred on the cell's box (ruling 5). The `files`
  entry: `id`, `image/svg+xml`, `created` 1, a `data:image/svg+xml;base64,` URL in
  the standard alphabet with padding. The picture: at most 2,000,000 bytes, UTF-8,
  well-formed XML without a declaration or a DOCTYPE, a root `svg` in the SVG namespace whose `width`, `height` and
  `viewBox` size are plain numbers within 0.01 of the element's; no `script` or
  `foreignObject` element; no attribute whose name starts with `on`; every `href`,
  `xlink:href` and `url(...)` (in attributes and in `style` elements) a `#id` of the
  picture or a `data:` URL; at least one drawing element. The stand-in writes a
  small picture of its own, with half the stroke as room on every side and room
  below for a label under the shape (above it too when the cell is turned), so that
  the checks on the box are exercised.
- Accepted either way: `containerId` null or absent on a text shape; a bound text
  centred on its shape's box before or after the box is rounded; for a drawn shape
  whose text is not empty, `label of an image is not exported` present or absent
  (whether the picture shows the label cannot be told from outside), but for a text
  of spaces only or with `noLabel=1`, where it must be there (ruling 9); for a drawn
  shape that ruling 4 leaves open (a number of its style above 1000 or below -1000,
  or a label of more than 100,000 characters), the image or the rectangle of the
  third round. Generated pages have no such cell; fixed cases of `out-drawn` do.
- Rules 6 and 7 as ruling 12 narrows them: the token `ellipse` or `rhombus` counts
  only without a `shape` key or with the key saying the same, so `ellipse;shape=cloud`
  is a drawn shape named `cloud`, `ellipse;shape=rhombus` a diamond (by its key) and
  `text;ellipse;shape=cloud` still a text. Hand case `shape-key-wins-over-a-token`
  (`out-cells`), faults `x-ellipse-token-wins` and `x-rhombus-token-wins`.
- Round trip of drawn shapes (ruling 11): the general rule of ruling 17 with the box
  within 0.03. The edges attached to a drawn shape, and their texts, are not held to their
  places: the first export clips them at the cell's box, the second at the box of
  the image shape the cell has become.
- Kept out of the cases, because the contract and its rulings do not decide them:
  number forms on which float readers differ (`5.`, `inf`); HTML comments and
  declarations; a bound text on an element whose id got a suffix; a child before its
  parent in the file; an attached end within 1e-6 of a rounding half; empty style
  values other than an empty marker.

## Running it

```
cargo build --release -p diagrove-cli -p diagrove-excalidrawjudge
target/release/diagrove-excalidrawjudge run --diagrove target/release/diagrove --out <dir> --jobs 8
```

`--only <area>` runs one area or one row (`X1`, `X3`, `X4`, `X5`), `--quick` an eighth of the generated cases,
`--time-limit <seconds>` changes the limit per command (10 seconds by default; a
command that does not end in that time fails its case). The run writes
`summary.json`, `table.txt` and `report.html` to `--out`, and keeps the input, output
and messages of each failing case there. The exit status is 0 when every case passes.

## The judge judged

The crate holds a stand-in for `diagrove` (`from-excalidraw`, `to-excalidraw`, `info`
and `convert` subcommands of the judge's own binary) that implements the contract through the same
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
