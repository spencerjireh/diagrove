# diagrove-mermaidjudge

The black-box judge for Mermaid support: rows M1 to M5 of `docs/specs/12-evals.md`
("Mermaid"). For M1 to M3 it runs `diagrove mermaid <file> --structure` and
`diagrove mermaid <file> -o out.drawio` and judges what they print, write and exit with
against `docs/specs/06-mermaid.md` ("Contract (M5, first round)"). For M4 (live blocks,
"Contract (M5, second round): live blocks") it also runs `diagrove mermaid --block`,
`convert`, `apply` and `export` on files it writes itself. Every case names the sentence
it checks (`run --list-cases` prints them).

It was written from 06 and 12-evals alone (decision D18). Of the product it read only
the shared types and the command line (`crates/mermaid/src/structure.rs`, `source.rs`,
`lib.rs`, `crates/cli/src/mermaid.rs`); it does not read the flowchart or sequence
parsers or `crates/layout`. It reads the written file with `diagrove-compat-drawio` and
`diagrove-model`, takes element bounds and edge routes from `diagrove-scene` and label
sizes from `diagrove-text`.

The M4 part was written the same way, from the second round's contract and the
commands' `--help`, without reading `crates/mermaid/src`, `crates/scene`,
`crates/compat-drawio`, `crates/replica`, `crates/app`, `crates/cli/src` or
`crates/server`. Files that hold a live block are read and written by the judge's own
reader and writer (`src/cells.rs`, on `roxmltree`), never through
`diagrove-compat-drawio`, because what that crate does with a block is what is judged.
Only the natural diagram's file, which has no block, goes through it and
`diagrove-scene`, for the `bounds` of 09.

The M5 part (the export of native shapes, "Contract (M5, fourth round)") was written
from that section and the `--help` of `diagrove to-mermaid`, without reading
`crates/mermaid/src/export*` or `crates/cli/src/to_mermaid.rs`. It runs
`diagrove to-mermaid` on pages it holds itself (`src/judge/exportpages.rs`, and the
hand-written files of `corpus/judge/mermaid/export`), compares the output byte for
byte with what its own implementation of the rules gives (`src/stub/export.rs`), reads
the output back with `diagrove mermaid --structure`, and holds it to what upstream
Mermaid read from the same source (`export/upstream.json`). `tests/export.rs` holds
that implementation to the hand-written files and tables. The areas and their counts
are in 12-evals, "Fourth round".

## Running it

Against the product at integration (2026-12-24): 3268 of 3312 on first contact, 3312 of
3312 after the fixes. When the suite was written the parsers did not exist, so its
author had only run it against the reference stub.

```bash
cargo build --release -p diagrove-cli -p diagrove-mermaidjudge
target/release/diagrove-mermaidjudge run --diagrove target/release/diagrove
```

M4 alone, or M5 alone:

```bash
target/release/diagrove-mermaidjudge run --diagrove target/release/diagrove --only M4
target/release/diagrove-mermaidjudge run --diagrove target/release/diagrove --only M5
```

After a page of M5 is added or changed, the oracle's records are written again (the
second command needs the container of `scripts/reference/mermaid`):

```bash
target/release/diagrove-mermaidjudge export-sources
scripts/reference/mermaid/run.sh
```

Against `main` when M4 was written (2026-12-25), where the live-block functions are
stubs and there is neither `--block` nor `Detach`: 309 of 3335 M4 cases, which are the
cases a page without any expansion passes (unique IDs, the same bytes twice, edges
that must stay where they are). The builders' work had not been merged; the integrator
runs M4 against it then.

| Option | Default | |
|---|---|---|
| `--diagrove <path>` | required | the binary to judge |
| `--corpus <dir>` | `corpus/judge/mermaid` | the sources and expected structures |
| `--out <dir>` | `parity-out/mermaid` | reports, and under `work/` what each case wrote |
| `--only <text>` | all | a group (`M1`, `M5`), an area (`f-direction`, `l-scale`, `x-shapes`), part of a case name, `third` (the cases of M1 to M4 about class, state and ER diagrams) or `earlier` (the rest of M1 to M4) |
| `--jobs <n>` | 4 | sources judged at once |
| `--list-cases` | | the cases and, per area, the sentence checked |
| `--stub` | | judge the reference stub in this crate instead |
| `--fault <name>` | | with `--stub`: one seeded fault |
| `--seeded-faults` | | the control and every fault; writes `detection.txt`, `.json`, `.html` |
| `--list-faults` | | the faults and what each bends |

It writes `summary.json`, `table.txt` and `report.html`. The report shows each failing
case with its source and, where the case judged a written file, a picture of that file:
`diagrove render` of it when that works, else the judge's own drawing of the element
boxes and routes with their roles. The last line printed is `N of M cases pass`; the
exit status is 0 when all pass, 1 when a case fails, 2 when the judge could not run.

A case is one area on one source, named `<area>/<source>`. A source is judged in an
area only when it has something the area's rule speaks about (a diagram without
subgraphs has no containment case).

## What each group checks

### M1: the structure is upstream's (290 cases)

`--structure` must exit 0 and print JSON equal to `expected/<name>.json`, compared
value by value; a failure names the first difference by path
(`edges[3].end: "arrow", expected "circle"`). The expected files come from upstream
Mermaid 13.0.0 (see "The oracle"). 186 flowcharts and 104 sequence diagrams.

### M2: the written file (2685 cases)

`-o` must exit 0 and write a `.drawio` file. The file is judged against the structure
the same run of the implementation prints, so a fault in the parser fails M1 once and
not every M2 case as well. Areas, flowcharts: one page, one layer, every element with a
role (`f-file`); exactly one element per role and none left over (`f-roles`); labels
(`f-labels`); edges connected to the shapes of their ends (`f-connect`); subgraph
children (`f-children`); no overlap (`f-overlap`); containment (`f-contain`); edges
point in the direction (`f-direction`); a subgraph's own direction
(`f-own-direction`); link length (`f-length`); a node fits its label (`f-size`);
circles (`f-circle`); the style of each shape (`f-shapes`); dotted, thick and invisible
edges (`f-lines`); edge ends (`f-ends`); `style` properties (`f-styles`); the same
bytes on a second run (`f-same`). Sequence diagrams: `s-file`, `s-roles`, `s-labels`,
participants in a row (`s-participants`), lifelines (`s-lifelines`), messages top to
bottom (`s-order`), messages between lifelines (`s-messages`), a message to oneself
(`s-self`), notes (`s-notes`), block frames (`s-frames`), boxes (`s-boxes`), `s-same`.

Bounds are those of 09: a shape's box in page coordinates, an edge's route from
`diagrove-scene`. Lengths compare with a tolerance of 0.01.

### M3: bad source (337 cases)

- Refusals (`m3-parse` 68 sources, `m3-type` 40, `m3-syntax` 14). Each source is run
  three ways: `--structure`, `--structure -o`, `-o` alone. Each must exit 2; standard
  output, where the structure was asked for, must be exactly
  `{"error":{"kind","line","message"}}` with the expected kind and a line from
  `refusals.json`; standard error must carry `<file>: line <n>: <message>` with the
  same line and message; no file may be written. Every `m3-parse` source is one
  upstream 13.0.0 refuses at that line; every `m3-syntax` source is one upstream
  accepts; every `m3-type` source starts a diagram type upstream detects.
- Robustness (`m3-large` 29 sources of 1 MB, `m3-fragments` 60, `m3-generated` 12,
  `m3-mutated` 114 seeded mutations of corpus sources). The command must end within
  5 s with exit status 0 or 2, not by a signal; with 0 the output must be JSON with a
  `type`, with 2 an error object naming a line inside the source; a `-o` run that exits
  2 must write nothing. The generators are seeded: every run sees the same sources.

### M4: live blocks (3335 cases)

Every M4 case starts from a file the judge writes: a page with a live block as the
document holds it (a shape with the property `mermaid` = `block` and the source as its
label), or a file form made by hand as another editor might leave it. The block's
expansion is read from what `diagrove convert` (or `apply`) writes, and compared with
the natural diagram, which is what `diagrove mermaid <source> -o` writes for the same
source. The natural box is the union of the `bounds` of that file's elements.

The generated elements are paired with the natural diagram's parent by parent, in the
order of the children. Lengths compare with a tolerance of 0.01.

- The fit, at fifteen boxes for each of 12 sources written for M4
  (`corpus/judge/mermaid/live/lv-*`): the natural size, twice it, wide, tall, smaller,
  640 by 480, 16 by 9, no width, no height, neither, a negative width, inside a group
  with other properties on the block, and three boxes that are not shown. Per box:
  the tree and the order of the generated children with ordinary children present
  (`l-tree`), roles (`l-roles`), one scale for sizes, positions, free ends, waypoints
  and label offsets (`l-scale`), the centring (`l-centre`), font sizes (`l-font`; a
  style without `fontSize` has the renderer's size, 12 for a shape and 11 for an edge),
  styles, labels and flags otherwise as the natural ones (`l-unscaled`), the block's
  own attributes and everything that is not generated left as it was (`l-form`),
  unique IDs (`l-ids`), the same bytes on a second run (`l-same`). A block that is
  invisible, inside a collapsed group or on a hidden layer must pass all of them
  (`l-hidden`). One box for each of the 290 sources of the first round, for
  `l-tree`, `l-roles`, `l-scale`, `l-centre` and `l-font`, so that every kind of
  generated element meets the fit rule.
- Refused sources (`l-error`, 131 cases): 7 sources written for M4 (`live/lr-*`, among
  them one longer than 2,000 characters and one with characters of several bytes),
  the first round's refused sources, an empty source and a box without a size. The
  line and message are those `diagrove mermaid --structure` gives the same source;
  the one generated element must have the role `error`, fill the block's box, come
  before the ordinary children, not be HTML, and its label must be
  `line <n>: <message>`, a line break and the first 2,000 characters. `l-limit`:
  99,999, 100,000, 100,001 and 200,000 bytes, bytes and not characters, and that
  `mermaid -o` itself has no such limit.
- The file form read back (`l-read`, `l-repoint`): a file form whose generated
  shapes no longer match the source, with shapes drawn into them, a marked shape
  under an ordinary child, ordinary children, and edges from outside to each. The
  result must be the true expansion; the edges must end at the block, and those to
  an ordinary child or to the block stay. That the label is restored is seen through
  a `SpliceLabel` at the end of the source. `l-not-kept`: a file Diagrove wrote, with
  a generated shape changed, one deleted and one added, converts back to what it was.
  `l-roundtrip`: a file form, a detached file and the file of `--block` each convert
  to the same bytes, and `apply` with no operations writes the same bytes.
- `mermaid --block` (`l-block`): a root, one layer and the block; the ID `block`, at
  0,0, the natural size, the editor's style, the file's text as the source, its
  expansion; and `mermaid -o` without `--block` still writes no block.
- Operations (`l-ops`): `CreateElement` with the property, `SetLabel`, `SpliceLabel`
  (counted in characters), `Resize`, `Move`, `SetProperty`, `DeleteElements`, an edge
  created to the block, and refused sources given to each, which no operation checks.
- `Detach` (`l-detach-block`, `l-detach-children`, `l-detach-refused`): the block
  keeps its ID, geometry, style, other properties, edges and ordinary children, has no
  label and no `mermaid`; the file differs from the file form in those two attributes
  only, whether the detach starts from the document's form or the file form; twelve
  refusals (not a block, an edge, a layer, no such element, twice, refused, empty and
  too long sources), each exit status 2, nothing written and the refusal on standard
  error.
- Pictures (`l-picture`): `diagrove export` to PNG, compared pixel by pixel. The page
  with the block, its file form and the detached page give the same picture; the
  page with an empty box in the block's place gives another.
- Robustness: 28 odd files (`l-odd`: blocks in blocks sixty deep, a block that is its
  own parent, an edge or a layer marked as a block, boxes of 1e300, `NaN` and 1e-300,
  generated shapes in a ring, 300 blocks) that `convert` must write and a `Detach`
  must do or refuse; the 215 bad sources of M3 as blocks of one page (`l-robust`),
  converted and exported, where `export` may refuse a picture over its size limit
  with a message that names the limit and a status other than 0; and five pages of 100 blocks of 100,000 bytes each within
  30 s (`l-time`: comments, flowcharts, sequence diagrams, long labels, refused text).

### Third round: class, state and ER diagrams (5179 cases)

Written from 06 "Contract (M5, third round)" alone, in the design of the rounds
before it; `--only third` runs these cases, `--only earlier` the other 7065.

| Stage | Class | State | ER | Mixed | All |
|---|---|---|---|---|---|
| M1 | 96 | 74 | 56 | | 226 |
| M2 | 945 | 710 | 511 | | 2166 |
| M3 | 124 | 93 | 93 | 5 | 315 |
| M4 | 967 | 804 | 696 | 5 | 2472 |

- M1 (`m1-class`, `m1-state`, `m1-er`): as for the first round. The sources (`cl-*`,
  `st-*`, `er-*`) cover every sentence of "Structure: class diagram", "Structure:
  state diagram", "Structure: ER diagram" and "Common to the three", the old
  spellings `classDiagram-v2` and `stateDiagram` among them.
- M2 (`c-*` 16 areas, `t-*` 13, `e-*` 12): the file and its roles (`file`, `roles`,
  `labels`, `connect`, `children`), the rules for all three (`overlap`, `contain`,
  `direction`, `size`), and per type: a class's members in their box (`c-members`),
  the swimlane and italic and underlined members (`c-style`), relation ends
  (`c-ends`), dotted lines (`c-lines`), notes outside every class and joined to
  theirs (`c-notes`), cardinalities shown (`c-cardinality`); a state's shapes by kind
  (`t-shapes`), notes on their side (`t-notes`), descriptions shown
  (`t-descriptions`); an entity's attributes in their box (`e-attributes`),
  relationship ends (`e-ends`) and dashed lines (`e-lines`); and the same bytes twice
  (`-same`). The checks are in `src/judge/third.rs`, on one view of the three types
  (boxes with rows, links, notes).
- M3: 40 `parse` refusals with their line (`no-cl-*`, `no-st-*`, `no-er-*`), 19
  `unsupported` ones (`un-cl-*`, `un-st-*`, `un-er-*`: a namespace in a namespace,
  backtick names, concurrent regions, cardinalities and lines as words, Markdown
  strings, the `@{ ... }` form, nesting past 64), and 256 bad sources: 40 of 1 MB,
  121 fragments (statements cut short, marks alone, odd Unicode), 18 generated, 77
  mutated. `st-nested-64` is accepted and `un-st-nested-65` refused at its line.
- M4: nothing new is needed for a block of the three types (06: "a live block holds
  any of them with no further rule"). Every new source is a block at one box (226
  sources in `l-tree`, `l-roles`, `l-scale`, `l-centre`, `l-font`, `l-lengths`), six
  sources in `live/` (`lv-class-*`, `lv-state-*`, `lv-er-*`) go through the fifteen
  boxes, the file form, round trips, `Detach` and pictures, three (`lr-class-*`,
  `lr-state-*`, `lr-er-*`) are refused in a block, and the bad sources of M3 are
  blocks too.

`l-lengths` is an area for every type (06 "Settled before integration (2026-12-26)"):
a generated element's `startSize`, `spacing`, `spacingTop`, `spacingBottom`,
`spacingLeft` and `spacingRight` are the natural ones times the block's scale, a key
the natural style lacks is not added, and `l-unscaled` compares the rest of the style
as before. It has 732 cases, 434 on the sources of the earlier rounds.

Five sources of the first round (`un-type-classdiagram`, `-v2`, `un-type-statediagram`,
`-v2`, `un-type-erdiagram`) asked for a type that is built now and are gone, with 16
cases: their five `m3-type` and five `l-error` cases, and the three of them that were
mutated in `m3-mutated` and `l-robust`. The mutated sources are still drawn by place
(every fourth accepted source, every third refused one, the three types after the
first two), with the five names kept as empty places, so every other mutated case is
the one it was.

Readings chosen where the contract leaves room (each is in the pull request that added
this round):

- A fork and a join are not held to "a box is at least as wide as its label": they
  are bars, and in `LR` a bar as wide as its label would be a block.
- "Everything else generated (... a cardinality's text ... a state's descriptions)
  carries `part:<owner role>`" is read as: a cardinality is drawn, as an element with
  role `part:relation:<index>` whose text is the cardinality (`c-cardinality`). For
  descriptions the ruling at first contact (2026-12-26) holds: they are shown by
  `part:state:<id>` elements, one per description or one whose label holds them one
  per line; each description is a whole line, and the lines, from the top element
  down, are in the order of `descriptions` (`t-descriptions`).
- An end state is an `ellipse` with `shape=endState`, or an ellipse with a filled
  `part:` ellipse inside it. "Filled" is a `fillColor` other than `none`.
- "Below its label" is below the lines of the label at the box's font size.
- "Overlap ... unless one contains the other" is by geometry for boxes, by the tree
  for containers; a note may lie inside a composite whose box holds it.
- A block note's text is upstream's: the lines between `note` and `end note`, trimmed
  as a whole.
- Not judged: how `style` and `classes` show in the file for the three types, an
  unknown `direction` word, `:::` inside a class relation, a second label for one
  class, a `style` or `cssClass` for an id that is not there, and a note's label
  beyond being its text.

## What is not judged

- Likeness to upstream's picture (12-evals M2 as first written): this round judges the
  contract's layout rules, not upstream's SVG.
- How good a layout is beyond the rules: edge crossings, routes around nodes, spacing,
  label placement on edges, the look of actors, frames, activation bars and notes.
- The wording of error messages, and `message` beyond being a non-empty string.
- Memory use ("out of proportion" is judged by time alone).
- `click`, `title`, `accTitle`, `accDescr`, theme and config: accepted sources use them
  and M1 holds that they change nothing, nothing more.
- The library API and the editor ("Editor" in the second round's contract, and
  12-evals M3 "keeps its last good geometry"): the judge drives the command line only.
- Of live blocks: SVG export and `diagrove render` (pictures are judged as PNG from
  `export`), the agent API, the replica and saved versions, compressed pages, the
  wording of a refusal beyond `operation <index> (Detach) refused`, and the points
  listed as contract questions in the pull request that added M4 (a block under a
  block, a marked element in a block that has no `mermaid-source`, the relative
  position of an edge's label, a box with a negative size).
- The 1 MB cases leave out `a & b & ... --> c & d & ...` lists, whose edge count is
  quadratic in the source by the contract's own rule.

## The oracle

`scripts/reference/mermaid/run.sh` builds a container from `node` by digest, installs
`mermaid` 13.0.0 from a lock file with integrity hashes (38 packages, all MIT;
`npm ci --ignore-scripts`), and runs `structure.mjs` without a network. For each source
it calls `mermaid.prepare`, which parses without a browser, and writes the contract's
JSON to `corpus/judge/mermaid/expected/<name>.json`; for each refused source it records
whether upstream refuses it and at which line (`expected/upstream-refusals.json`).
`run.sh --check` regenerates into memory and fails on any difference from the
committed files. A judge run needs neither the container nor a network.

Where upstream's model differs from the contract's wording the adapter follows the
contract and records the source and the difference in
`expected/upstream-differences.json`; they are listed under "Contract questions" in
the pull request that added this crate.

For class, state and ER diagrams the adapter reads upstream's model and tree the same
way (`classDiagram`, `stateDiagram`, `erDiagram` in `structure.mjs`). Three things
are the contract's form of what upstream parsed: a member's `text` (upstream splits
it into name, parameters and return type; its kind, visibility and classifier are
upstream's), a state's `label` and `parent` (upstream keeps every text as a
description, and the last body as parent), and `style` (upstream resolves it when it
draws). Where upstream cannot be the oracle of a source at all, because it refuses
what the contract accepts or reads other things out of it, the source is named in
`corpus/judge/mermaid/contract-only.json` with the sentence of the contract; its
expected file is written by hand from that sentence and kept by the script, which
records what upstream does with it. There are 18: 15 accepted sources (a generic in a
generic, an annotation line or a `note for` as a class's first appearance, the
lollipop between two classes, a quoted relation label, `direction TD`, `title` and
`click` lines in state and ER diagrams, `classDef default` in a state diagram, a
`<<choice>>` after a transition named the state, a `state Name` line alone, a
relationship without a label) and 3 refused ones (the `@{ ... }` form in the three
types, which upstream calls an error).

## The judge judged

`src/stub` is a reference implementation, not recorded output: a second parser for
the diagram types (flowchart, sequence, and for the third round class, state and ER
in `src/stub/class.rs`, `state.rs`, `er.rs`, `third.rs` and `thirdlayout.rs`), written
from the contract, and a small layout that writes a real
`.drawio` file through `diagrove-compat-drawio`. `diagrove-mermaidjudge mermaid` has
the command line of `diagrove mermaid` and the judge runs it as a child process, the
way it runs the product. For M4 the stub also has `mermaid --block`, `convert`,
`apply` and `export` (`src/stub/live.rs`): it reads a page with the judge's own
reader, reads the file form back into blocks, applies the operations the judge uses,
expands each block from the stub's own natural diagram, and writes the page; its
`export` draws outlines, which is enough to tell two pictures apart. It passes every
case. The environment variable `DIAGROVE_MERMAIDJUDGE_FAULT` turns on one of 356
seeded faults (M1 111, M2 132, M3 32, M4 81; 163 of them for the third round and the
style lengths), each bending one rule; each is caught by
at least one case of its own group. An M4 fault is run on the cases of the area it is
seeded for.

`cargo test -p diagrove-mermaidjudge` runs the control on every case, each fault until
the first case of its group that catches it, and checks the corpus against the
recorded upstream answers. The test's stub is a debug build, so the control lets the
time limits of `m3-large` and `l-time` through and asserts everything else. `run --seeded-faults` runs each fault on every case of its
group; its table:

| Group | Fault | What it bends | Cases that catch it | First |
|---|---|---|---|---|
| M1 | `td-not-tb` | a header TD gives the direction LR | 4 | `m1-flowchart/fc-combo-review` |
| M1 | `nodes-sorted` | nodes are listed by id, not by first appearance | 24 | `m1-flowchart/fc-combo-bt-subgraphs` |
| M1 | `later-text-ignored` | a later statement does not replace a node's text and shape | 2 | `m1-flowchart/fc-shape-replaced-later` |
| M1 | `stadium-is-round` | a([t]) is read as round | 10 | `m1-flowchart/fc-bare-mention-keeps-shape` |
| M1 | `trapezoids-swapped` | a[/t\] and a[\t/] are swapped | 4 | `m1-flowchart/fc-shape-inv-trapezoid` |
| M1 | `quotes-kept` | the quotes around a text stay | 9 | `m1-flowchart/fc-combo-long-labels` |
| M1 | `break-kept` | <br> stays as written | 6 | `m1-flowchart/fc-combo-long-labels` |
| M1 | `entity-kept` | entity codes are not decoded | 2 | `m1-flowchart/fc-text-entity-name` |
| M1 | `amp-order` | a & b --> c & d gives a-c, b-c, a-d, b-d | 2 | `m1-flowchart/fc-amp-both` |
| M1 | `chain-first-only` | a chain gives only its first edge | 28 | `m1-flowchart/fc-amp-chain` |
| M1 | `length-one` | every link has length 1 | 15 | `m1-flowchart/fc-combo-bt-subgraphs` |
| M1 | `start-ignored` | a leading <, o or x does not set start | 8 | `m1-flowchart/fc-combo-all-links-labels` |
| M1 | `open-has-arrow` | --- ends in an arrow | 12 | `m1-flowchart/fc-chain-mixed-links` |
| M1 | `dotted-is-normal` | a dotted link is read as normal | 16 | `m1-flowchart/fc-chain-mixed-links` |
| M1 | `invisible-is-normal` | ~~~ is read as a normal link | 3 | `m1-flowchart/fc-combo-all-links-labels` |
| M1 | `inline-label-dropped` | the text of -- t --> is dropped | 8 | `m1-flowchart/fc-combo-pipeline` |
| M1 | `empty-label-not-null` | an edge without text has the label "" | 165 | `m1-flowchart/fc-amp-both` |
| M1 | `style-before-classes` | style a is applied before the node's classes | 1 | `m1-flowchart/fc-style-resolution-order` |
| M1 | `class-default-ignored` | classDef default is not applied | 3 | `m1-flowchart/fc-classdef-default` |
| M1 | `linkstyle-default-ignored` | linkStyle default is not applied | 3 | `m1-flowchart/fc-combo-styled` |
| M1 | `style-untrimmed` | style values keep their spaces | 1 | `m1-flowchart/fc-style-spaces` |
| M1 | `click-adds-class` | a click line adds the class clickable | 2 | `m1-flowchart/fc-click-href-ignored` |
| M1 | `subgraphs-by-end` | subgraphs are listed in the order of their end | 7 | `m1-flowchart/fc-combo-org` |
| M1 | `subgraph-count-all` | subGraph<n> counts every subgraph | 1 | `m1-flowchart/fc-subgraph-anonymous-after-named` |
| M1 | `subgraph-title-is-id` | a subgraph's title is its id | 13 | `m1-flowchart/fc-combo-bt-subgraphs` |
| M1 | `node-in-last-subgraph` | a node belongs to every subgraph that mentions it | 7 | `m1-flowchart/fc-combo-org` |
| M1 | `subgraph-end-is-node` | a subgraph named by an edge is also listed as a node | 6 | `m1-flowchart/fc-combo-deploy` |
| M1 | `subgraph-direction-dropped` | a subgraph's direction is null | 6 | `m1-flowchart/fc-combo-deploy` |
| M1 | `participants-declared-first` | declared participants come before mentioned ones | 1 | `m1-sequence/sq-order-mixed` |
| M1 | `alias-ignored` | a participant's label is its id | 10 | `m1-sequence/sq-alias` |
| M1 | `actor-is-participant` | an actor has the kind participant | 9 | `m1-sequence/sq-actor-declared` |
| M1 | `open-head-is-arrow` | -) has the head arrow | 5 | `m1-sequence/sq-arrow-dotted-async` |
| M1 | `dotted-message-solid` | a dotted message is solid | 34 | `m1-sequence/sq-activate-chain` |
| M1 | `both-is-arrow` | <<->> has the head arrow | 3 | `m1-sequence/sq-arrow-both-dotted` |
| M1 | `activate-flag-dropped` | + before the receiver does not set activate | 10 | `m1-sequence/sq-activate-chain` |
| M1 | `deactivate-on-receiver` | - sets activate instead of deactivate | 9 | `m1-sequence/sq-activate-chain` |
| M1 | `text-untrimmed` | a message's text keeps its spaces | 103 | `m1-sequence/sq-activate-chain` |
| M1 | `else-not-a-section` | else does not start a section | 8 | `m1-sequence/sq-block-alt` |
| M1 | `section-label-dropped` | a section's label is empty | 30 | `m1-sequence/sq-autonumber-blocks` |
| M1 | `rect-label-empty` | a rect's label is not its colour | 5 | `m1-sequence/sq-block-all-kinds` |
| M1 | `box-colour-missed` | rgb(...) and transparent are not read as a box colour | 4 | `m1-sequence/sq-box-rgb` |
| M1 | `box-label-not-null` | a box without a label has the label "" | 1 | `m1-sequence/sq-box-colour-only` |
| M1 | `autonumber-false` | autonumber stays false | 4 | `m1-sequence/sq-autonumber` |
| M1 | `note-over-one` | a note over A,B keeps only A | 8 | `m1-sequence/sq-autonumber-blocks` |
| M1 | `blocks-flattened` | a block inside a block is listed after it | 6 | `m1-sequence/sq-block-nested-alt-loop` |
| M2 | `two-pages` | the file has a second page | 290 | `f-file/fc-amp-both` |
| M2 | `role-missing` | the last node carries no mermaid property | 1416 | `f-file/fc-amp-both` |
| M2 | `role-twice` | a second element carries the first node's role | 1232 | `f-roles/fc-amp-both` |
| M2 | `node-label-is-id` | a node's label is its id | 48 | `f-labels/fc-amp-shapes` |
| M2 | `edge-label-missing` | edges carry no label | 25 | `f-labels/fc-amp-label` |
| M2 | `subgraph-title-missing` | a subgraph has no label | 34 | `f-labels/fc-combo-bt-subgraphs` |
| M2 | `edge-unconnected` | edges have no target | 181 | `f-connect/fc-amp-both` |
| M2 | `edge-to-wrong-end` | an edge to a subgraph is connected to a node inside it | 5 | `f-connect/fc-combo-deploy` |
| M2 | `children-on-layer` | a subgraph's nodes are children of the layer | 34 | `f-children/fc-combo-bt-subgraphs` |
| M2 | `nodes-overlap` | the nodes of a rank are placed on each other | 31 | `f-overlap/fc-amp-both` |
| M2 | `node-over-subgraph` | nodes outside a subgraph are placed in its band | 1 | `f-overlap/fc-subgraph-edge-inside-for-outside-nodes` |
| M2 | `subgraph-too-small` | a subgraph's box is half as wide as its contents | 28 | `f-contain/fc-combo-bt-subgraphs` |
| M2 | `sibling-subgraphs-overlap` | sibling subgraphs share one band | 6 | `f-overlap/fc-combo-org` |
| M2 | `direction-ignored` | every diagram is laid out top to bottom | 96 | `f-direction/fc-amp-shapes` |
| M2 | `direction-reversed` | the ranks run against the direction | 198 | `f-direction/fc-amp-both` |
| M2 | `own-direction-ignored` | a subgraph's own direction is not used | 5 | `f-own-direction/fc-combo-deploy` |
| M2 | `length-shrinks` | a longer link spans fewer ranks than a short one | 14 | `f-length/fc-combo-bt-subgraphs` |
| M2 | `node-too-small` | a node is half as wide as its label | 186 | `f-size/fc-amp-both` |
| M2 | `circle-not-square` | a circle is as wide as its text and as tall as its rank | 14 | `f-circle/fc-chain-five-shapes` |
| M2 | `diamond-not-rhombus` | a diamond is written as a rectangle | 13 | `f-shapes/fc-amp-shapes` |
| M2 | `stadium-no-arc` | a stadium has no arcSize | 10 | `f-shapes/fc-bare-mention-keeps-shape` |
| M2 | `cylinder-old-shape` | a cylinder is shape=cylinder | 7 | `f-shapes/fc-combo-network` |
| M2 | `dotted-not-dashed` | a dotted edge has no dashed=1 | 16 | `f-lines/fc-chain-mixed-links` |
| M2 | `thick-not-thicker` | a thick edge is as wide as a normal one | 13 | `f-lines/fc-chain-mixed-links` |
| M2 | `invisible-drawn` | an invisible edge is drawn | 3 | `f-lines/fc-combo-all-links-labels` |
| M2 | `circle-end-is-arrow` | a circle end is written as an arrow | 7 | `f-ends/fc-combo-all-links-labels` |
| M2 | `start-arrow-missing` | startArrow is never written | 8 | `f-ends/fc-combo-all-links-labels` |
| M2 | `open-end-default` | an open end writes no endArrow, which draw.io draws as an arrow | 12 | `f-ends/fc-chain-mixed-links` |
| M2 | `fill-not-mapped` | fill does not set fillColor | 17 | `f-styles/fc-class-many-nodes` |
| M2 | `stroke-width-not-mapped` | stroke-width does not set strokeWidth | 7 | `f-styles/fc-class-shorthand-shaped` |
| M2 | `font-colour-not-mapped` | color does not set fontColor | 5 | `f-styles/fc-class-shorthand` |
| M2 | `dasharray-not-mapped` | stroke-dasharray does not set dashed | 2 | `f-styles/fc-linkstyle-dasharray` |
| M2 | `link-stroke-not-mapped` | an edge's stroke does not set strokeColor | 8 | `f-styles/fc-combo-deploy` |
| M2 | `not-deterministic` | the file carries the time it was written | 290 | `f-same/fc-amp-both` |
| M2 | `end-box-missing` | there is no participant-end | 312 | `s-roles/sq-activate-chain` |
| M2 | `participant-label-is-id` | a participant's box shows its id | 10 | `s-labels/sq-alias` |
| M2 | `message-label-missing` | messages carry no text | 103 | `s-labels/sq-activate-chain` |
| M2 | `activation-missing` | activations are not drawn | 11 | `s-roles/sq-activate-chain` |
| M2 | `message-index-by-section` | message indexes start again in each block | 125 | `s-roles/sq-autonumber-blocks` |
| M2 | `participants-reversed` | participants stand right to left | 102 | `s-participants/sq-activate-chain` |
| M2 | `tops-stepped` | each participant's box is lower than the one before | 102 | `s-participants/sq-activate-chain` |
| M2 | `participants-overlap` | participant boxes are 20 apart whatever their width | 102 | `s-participants/sq-activate-chain` |
| M2 | `lifeline-off-centre` | a lifeline starts at its box's left edge | 217 | `s-lifelines/sq-activate-chain` |
| M2 | `lifeline-short` | a lifeline stops short of the participant-end | 104 | `s-lifelines/sq-activate-chain` |
| M2 | `messages-same-height` | a message straight after another is at the same height | 33 | `s-order/sq-activate-chain` |
| M2 | `message-slanted` | a message ends lower than it starts | 101 | `s-messages/sq-activate-chain` |
| M2 | `message-to-neighbour` | a message stops one lifeline short | 101 | `s-messages/sq-activate-chain` |
| M2 | `self-message-left` | a message to oneself loops on the left | 9 | `s-self/sq-activate-self` |
| M2 | `note-over-narrow` | a note over two participants covers only the first | 8 | `s-notes/sq-autonumber-blocks` |
| M2 | `note-wrong-side` | a note left of a participant is on its right | 5 | `s-notes/sq-combo-all` |
| M2 | `note-at-top` | notes are placed above the first message | 18 | `s-notes/sq-autonumber-blocks` |
| M2 | `frame-misses-last` | a block's frame ends above its last message | 31 | `s-frames/sq-autonumber-blocks` |
| M2 | `nested-frame-wider` | a nested block's frame is wider than the one around it | 6 | `s-frames/sq-block-nested-alt-loop` |
| M2 | `box-misses-last` | a box does not reach its last participant | 11 | `s-boxes/sq-box-alias` |
| M3 | `refusal-exits-one` | a refused source exits with status 1 | 296 | `m3-parse/no-empty` |
| M3 | `other-type-is-parse` | another diagram type is refused with kind parse | 40 | `m3-type/un-type-agentflow` |
| M3 | `unsupported-syntax-is-parse` | syntax not built yet is refused with kind parse | 14 | `m3-syntax/un-fc-icon-node` |
| M3 | `markdown-drawn` | a Markdown string is drawn as plain text | 4 | `m3-syntax/un-fc-markdown-after-front-matter` |
| M3 | `create-ignored` | create and destroy are read and ignored | 3 | `m3-syntax/un-sq-create` |
| M3 | `line-off-by-one` | an error names the line after | 235 | `m3-parse/no-empty` |
| M3 | `line-after-stripping` | lines are counted without front matter and comments | 9 | `m3-parse/no-fc-error-after-directive-and-blank` |
| M3 | `line-of-last-error` | an error names the last wrong line, not the first | 3 | `m3-parse/no-fc-first-of-two-errors` |
| M3 | `error-not-on-stdout` | --structure prints nothing for a refused source | 296 | `m3-parse/no-empty` |
| M3 | `error-extra-key` | the error JSON has a column | 296 | `m3-parse/no-empty` |
| M3 | `stderr-no-line` | standard error does not name the line | 122 | `m3-parse/no-empty` |
| M3 | `refused-writes-file` | a refused source writes an empty file | 285 | `m3-parse/no-empty` |
| M3 | `unclosed-bracket-accepted` | a node text that is never closed runs to the end of the line | 6 | `m3-parse/no-fc-error-after-directive-and-blank` |
| M3 | `end-without-block-accepted` | an end with nothing to close is ignored | 2 | `m3-parse/no-fc-end-without-subgraph` |
| M3 | `deactivate-inactive-accepted` | deactivating an inactive participant is accepted | 2 | `m3-parse/no-sq-deactivate-inactive` |
| M3 | `panic-on-open-directive` | a directive that is not closed on its line panics | 4 | `m3-large/directive-never-closed` |
| M3 | `panic-when-deep` | nesting deeper than 2000 overflows | 4 | `m3-large/flowchart-nested-subgraphs` |
| M3 | `hang-on-trailing-amp` | a line that ends in & is read for ever | 3 | `m3-fragments/trailing-amp` |
| M3 | `slow-when-large` | a source over 500 kB takes 8 s | 29 | `m3-large/flowchart-same-edge` |
| M3 | `exit-three-on-nul` | a NUL character exits with status 3 | 11 | `m3-fragments/nul` |
| M3 | `line-zero` | an error in the header names line 0 | 26 | `m3-parse/no-fc-bad-direction` |
| M4 | `fit-largest` | the scale is the larger of w / nw and h / nh | 801 | `l-scale/lv-flow-long-labels@wide` |
| M4 | `fit-stretch` | the width and the height are scaled each by its own ratio | 538 | `l-scale/lv-flow-long-labels@wide` |
| M4 | `fit-not-positive` | a box without a width or a height still scales the diagram | 132 | `l-scale/lv-flow-long-labels@zero-width` |
| M4 | `fit-top-left` | the scaled diagram is put at the block's top left corner | 311 | `l-centre/lv-flow-long-labels@wide` |
| M4 | `points-not-scaled` | free ends and waypoints keep their natural positions | 306 | `l-scale/lv-seq-actors-boxes@natural` |
| M4 | `nested-shifted` | elements inside a generated container are moved as the top ones are | 41 | `l-scale/lv-flow-subgraphs@natural` |
| M4 | `font-not-scaled` | font sizes are not scaled | 291 | `l-font/lv-flow-long-labels@double` |
| M4 | `font-edges-as-shapes` | an edge without fontSize is scaled from 12, a shape's default, not 11 | 449 | `l-font/lv-flow-long-labels@natural` |
| M4 | `stroke-scaled` | stroke widths are scaled with the block | 180 | `l-unscaled/lv-flow-long-labels@natural` |
| M4 | `children-flat` | every generated element is a child of the block | 244 | `l-tree/lv-flow-subgraphs@natural` |
| M4 | `generated-after-ordinary` | generated children come after the block's ordinary children | 470 | `l-tree/lv-flow-long-labels@natural` |
| M4 | `generated-reversed` | generated children are in the reverse of the natural order | 1717 | `l-tree/lv-flow-long-labels@natural` |
| M4 | `edge-ends-not-mapped` | generated edges name the natural diagram's IDs as their ends | 495 | `l-tree/lv-flow-long-labels@natural` |
| M4 | `roles-missing` | generated elements carry no mermaid property | 2482 | `l-tree/lv-flow-long-labels@natural` |
| M4 | `role-prefixed` | a role is written with the block's ID in front | 470 | `l-roles/lv-flow-long-labels@natural` |
| M4 | `ids-clash` | generated IDs are not checked against the page's | 2 | `l-ids/taken-by-ordinary-elements` |
| M4 | `ids-natural` | generated elements keep the natural diagram's IDs | 3 | `l-ids/two-blocks-one-source` |
| M4 | `ids-not-the-same` | generated IDs carry the time | 145 | `l-same/lv-flow-long-labels@natural` |
| M4 | `hidden-not-expanded` | a block that is not visible is not expanded | 12 | `l-hidden/lv-flow-long-labels@invisible` |
| M4 | `collapsed-not-expanded` | a block inside a collapsed container is not expanded | 12 | `l-hidden/lv-flow-long-labels@collapsed` |
| M4 | `error-no-element` | a refused source gives no generated element | 131 | `l-error/lr-long` |
| M4 | `error-label-no-line` | the error element's label does not name the line | 131 | `l-error/lr-long` |
| M4 | `error-label-one-line` | the error and the source are on one line | 131 | `l-error/lr-long` |
| M4 | `error-whole-source` | the error element shows the whole source | 2 | `l-error/lr-long` |
| M4 | `error-2000-bytes` | the source is cut at 2,000 bytes | 1 | `l-error/lr-multibyte` |
| M4 | `error-html` | the error element's label is HTML | 131 | `l-error/lr-long` |
| M4 | `error-box-fixed` | the error element is 120 by 60 | 131 | `l-error/lr-long` |
| M4 | `limit-by-characters` | the limit counts characters | 1 | `l-limit/bytes-not-characters` |
| M4 | `limit-off-by-one` | a source of exactly 100,000 bytes is too long | 1 | `l-limit/100000-bytes` |
| M4 | `no-limit` | there is no limit | 3 | `l-limit/100001-bytes` |
| M4 | `too-long-message` | the message is too long, not source too long | 3 | `l-limit/100001-bytes` |
| M4 | `label-kept` | the file form keeps the source in the label too | 180 | `l-form/lv-flow-long-labels@natural` |
| M4 | `source-attribute-last` | mermaid-source is the block's last attribute | 180 | `l-form/lv-flow-long-labels@natural` |
| M4 | `ordinary-dropped` | the block's ordinary children are not written | 180 | `l-form/lv-flow-long-labels@natural` |
| M4 | `read-label-not-restored` | reading leaves the block's label empty | 5 | `l-read/stale-shapes-replaced` |
| M4 | `read-label-wins` | a label beside mermaid-source is taken as the source | 1 | `l-read/label-beside-source` |
| M4 | `read-generated-kept` | reading keeps the generated shapes of the file | 11 | `l-read/stale-shapes-replaced` |
| M4 | `read-direct-only` | reading drops only direct children that carry mermaid | 3 | `l-read/marked-under-ordinary-dropped` |
| M4 | `read-below-kept` | what is below a dropped element moves to the block | 3 | `l-read/drawn-into-generated-dropped` |
| M4 | `read-ordinary-dropped` | reading drops every child of the block | 2 | `l-read/ordinary-children-kept` |
| M4 | `edges-not-repointed` | an edge to a dropped element keeps its end | 5 | `l-repoint/to-generated` |
| M4 | `edge-targets-not-repointed` | only the source end of an edge is connected to the block | 4 | `l-repoint/to-generated` |
| M4 | `edges-dropped` | an edge to a dropped element is dropped | 5 | `l-repoint/to-generated` |
| M4 | `changes-kept` | generated shapes found in a file are kept as they are | 12 | `l-not-kept/lv-flow-long-labels` |
| M4 | `rewrite-adds-line` | converting a file form adds a line break at the end | 26 | `l-roundtrip/lv-flow-long-labels` |
| M4 | `block-other-id` | --block names the block block-1 | 12 | `l-block/lv-flow-long-labels` |
| M4 | `block-no-style` | --block gives the block no style | 12 | `l-block/lv-flow-long-labels` |
| M4 | `block-at-natural-origin` | --block puts the block away from 0,0 | 12 | `l-block/lv-flow-long-labels` |
| M4 | `block-fixed-size` | --block makes the block 120 by 60 | 12 | `l-block/lv-flow-long-labels` |
| M4 | `block-second-layer` | --block writes a second layer | 12 | `l-block/lv-flow-long-labels` |
| M4 | `create-drops-properties` | CreateElement ignores properties | 3 | `l-ops/create-flowchart` |
| M4 | `operations-check-source` | SetLabel and CreateElement refuse a refused source | 2 | `l-ops/set-label-refused-source` |
| M4 | `splice-ignored-on-blocks` | SpliceLabel does nothing to a block | 2 | `l-ops/splice-label` |
| M4 | `detach-new-id` | Detach gives the block another ID | 36 | `l-detach-block/lv-flow-long-labels` |
| M4 | `detach-keeps-label` | Detach leaves the source in the label | 12 | `l-detach-block/lv-flow-long-labels` |
| M4 | `detach-keeps-property` | Detach changes the mermaid property instead of removing it | 12 | `l-detach-block/lv-flow-long-labels` |
| M4 | `detach-drops-properties` | Detach removes the block's other properties | 36 | `l-detach-block/lv-flow-long-labels` |
| M4 | `detach-resets-style` | Detach clears the block's style | 36 | `l-detach-block/lv-flow-long-labels` |
| M4 | `detach-natural-size` | Detach resizes the block to the natural size | 36 | `l-detach-block/lv-flow-long-labels` |
| M4 | `detach-drops-edges` | Detach removes the edges connected to the block | 36 | `l-detach-block/lv-flow-long-labels` |
| M4 | `detach-drops-ordinary` | Detach removes the block's ordinary children | 36 | `l-detach-block/lv-flow-long-labels` |
| M4 | `detach-natural-geometry` | Detach gives the children their natural geometry | 24 | `l-detach-children/lv-flow-long-labels` |
| M4 | `detach-no-roles` | the detached children carry no role | 24 | `l-detach-children/lv-flow-long-labels` |
| M4 | `detach-new-ids` | the detached children get other IDs than the expansion's | 24 | `l-detach-children/lv-flow-long-labels` |
| M4 | `detach-any-shape` | Detach of a shape that is not a block does nothing | 4 | `l-detach-refused/ordinary-shape` |
| M4 | `detach-refused-source` | Detach of a refused source detaches the error element | 5 | `l-detach-refused/refused-source` |
| M4 | `refused-detach-writes` | a refused Detach writes the file | 12 | `l-detach-refused/ordinary-shape` |
| M4 | `refused-detach-exits-one` | a refused Detach exits with status 1 | 12 | `l-detach-refused/ordinary-shape` |
| M4 | `picture-without-diagram` | export draws a block as its own shape only | 25 | `l-picture/lv-flow-long-labels@detached` |
| M4 | `picture-natural-scale` | export draws the diagram at its natural size | 12 | `l-picture/lv-flow-long-labels@detached` |
| M4 | `panic-on-zero-box` | a block without a width panics | 216 | `l-tree/lv-flow-long-labels@zero-width` |
| M4 | `panic-on-nested-block` | a block inside a block panics | 4 | `l-odd/block-in-block` |
| M4 | `slow-many-blocks` | a page of 100 large blocks takes 45 s | 5 | `l-time/hundred-blocks-comments` |
| M4 | `lengths-not-scaled` | startSize and the spacings are not scaled with the block | 143 | `l-lengths/lv-class-members@double` |
| M4 | `startSize-not-scaled` | a swimlane's startSize is not scaled | 128 | `l-lengths/lv-class-members@double` |
| M4 | `spacing-not-scaled` | spacing is not scaled | 15 | `l-lengths/lv-state-notes-fork@double` |
| M4 | `spacingTop-not-scaled` | spacingTop is not scaled | 12 | `l-lengths/lv-class-namespaces-notes@double` |
| M4 | `spacingBottom-not-scaled` | spacingBottom is not scaled | 12 | `l-lengths/lv-class-namespaces-notes@double` |
| M4 | `spacingLeft-not-scaled` | spacingLeft is not scaled | 67 | `l-lengths/lv-class-members@double` |
| M4 | `spacingRight-not-scaled` | spacingRight is not scaled | 12 | `l-lengths/lv-class-namespaces-notes@double` |
| M4 | `length-added` | every generated element gets a spacingTop, also where the natural style has none | 786 | `l-lengths/lv-class-members@natural` |
| M1 | `th-break-kept` | <br> stays as written in a label of the three types | 8 | `m1-class/cl-combo-shapes` |
| M1 | `th-entity-kept` | an entity code stays as written in a label of the three types | 5 | `m1-class/cl-label-break-entity` |
| M1 | `th-quotes-kept` | the quotes of a quoted label stay | 39 | `m1-class/cl-combo-shapes` |
| M1 | `th-direction-first-wins` | the first direction statement wins, not the last | 3 | `m1-class/cl-direction-last-wins` |
| M1 | `th-td-is-lr` | direction TD gives LR | 3 | `m1-class/cl-direction-td` |
| M1 | `th-class-statement-ignored` | a class or cssClass statement adds no class | 14 | `m1-class/cl-classdef-cssclass` |
| M1 | `th-title-is-statement` | a title line is read as a statement of the diagram | 3 | `m1-class/cl-ignored-title` |
| M1 | `th-click-adds-class` | a click statement adds the class clickable | 3 | `m1-class/cl-ignored-click` |
| M1 | `th-class-default-ignored` | classDef default is not applied | 3 | `m1-class/cl-style-order` |
| M1 | `th-style-before-classes` | a style statement is applied before the classes, so a class wins | 3 | `m1-class/cl-style-over-class` |
| M1 | `cl-v2-refused` | the header classDiagram-v2 is refused | 1 | `m1-class/cl-v2-header` |
| M1 | `cl-aggregation-is-composition` | o-- is read as a composition | 9 | `m1-class/cl-combo-shapes` |
| M1 | `cl-annotation-line-ignored` | an annotation on a line of its own is dropped | 5 | `m1-class/cl-annotation-line` |
| M1 | `cl-annotation-untrimmed` | an annotation keeps the spaces inside << >> | 1 | `m1-class/cl-annotation-spaced` |
| M1 | `cl-body-members-first` | the members of a body come before the earlier member statements | 2 | `m1-class/cl-member-trim` |
| M1 | `cl-cardinalities-swapped` | the two cardinalities of a relation are swapped | 6 | `m1-class/cl-combo-shop` |
| M1 | `cl-cardinality-dropped` | a relation's cardinalities are null | 6 | `m1-class/cl-combo-shop` |
| M1 | `cl-classes-sorted` | classes are listed by id, not by first appearance | 29 | `m1-class/cl-annotations-several-classes` |
| M1 | `cl-classifier-kept` | the classifier stays in a member's text | 6 | `m1-class/cl-combo-shapes` |
| M1 | `cl-dotted-is-solid` | .. is read as a solid line | 13 | `m1-class/cl-annotations-several-classes` |
| M1 | `cl-ends-swapped` | the ends of a relation are swapped | 63 | `m1-class/cl-annotations-several-classes` |
| M1 | `cl-generic-in-id` | the generic part stays in a class's id | 3 | `m1-class/cl-generic` |
| M1 | `cl-generic-label-plain` | a generic class's label leaves out <T> | 3 | `m1-class/cl-generic` |
| M1 | `cl-label-is-id` | a class's label is its id | 6 | `m1-class/cl-combo-shop` |
| M1 | `cl-label-not-null` | a relation without a label has the label "" | 64 | `m1-class/cl-annotations-several-classes` |
| M1 | `cl-lollipop-is-none` | ()-- is read as no end | 2 | `m1-class/cl-rel-lollipop-left` |
| M1 | `cl-member-generic-kept` | ~T~ stays as written in a member | 2 | `m1-class/cl-combo-shapes` |
| M1 | `cl-namespace-null` | a class in a namespace has no namespace | 7 | `m1-class/cl-combo-shop` |
| M1 | `cl-namespaces-sorted` | namespaces are listed by id | 2 | `m1-class/cl-namespace-relations-outside` |
| M1 | `cl-note-for-dropped` | a note for a class loses its class | 7 | `m1-class/cl-combo-shapes` |
| M1 | `cl-note-for-no-class` | a note for a class does not make the class | 1 | `m1-class/cl-order-note-for-first` |
| M1 | `cl-paren-not-method` | a member with parentheses is an attribute | 20 | `m1-class/cl-annotation-body` |
| M1 | `cl-static-is-abstract` | $ is read as abstract | 4 | `m1-class/cl-combo-shop` |
| M1 | `cl-triangle-is-dependency` | <|-- is read as a dependency | 19 | `m1-class/cl-annotations-several-classes` |
| M1 | `cl-visibility-kept` | the visibility stays in a member's text | 23 | `m1-class/cl-annotation-body` |
| M1 | `st-v2-refused` | the header stateDiagram-v2 is refused | 73 | `m1-state/st-classdef-class` |
| M1 | `st-inner-direction-used` | a direction inside a composite sets the diagram's direction | 2 | `m1-state/st-direction-inner` |
| M1 | `st-as-ignored` | state "Text" as Name gives no label | 8 | `m1-state/st-combo-player` |
| M1 | `st-choice-is-state` | <<choice>> gives a plain state | 5 | `m1-state/st-combo-order` |
| M1 | `st-composite-is-state` | a state with a body is a plain state | 18 | `m1-state/st-combo-order` |
| M1 | `st-description-not-label` | a state with one description keeps its id as label | 5 | `m1-state/st-combo-door` |
| M1 | `st-first-description-is-label` | the first of several descriptions becomes the label | 3 | `m1-state/st-combo-player` |
| M1 | `st-join-is-fork` | <<join>> gives a fork | 3 | `m1-state/st-combo-order` |
| M1 | `st-label-not-null` | a transition without a label has the label "" | 71 | `m1-state/st-classdef-class` |
| M1 | `st-note-lines-spaced` | the lines of a block note are not trimmed as a whole | 2 | `m1-state/st-combo-player` |
| M1 | `st-note-no-state` | a note does not make its state | 2 | `m1-state/st-note-makes-state` |
| M1 | `st-note-side-swapped` | left of is read as right of | 13 | `m1-state/st-combo-door` |
| M1 | `st-parent-is-last` | a state's parent is the last composite it appears in | 3 | `m1-state/st-layout-composites-across` |
| M1 | `st-parent-null` | a state in a composite has no parent | 18 | `m1-state/st-combo-order` |
| M1 | `st-star-always-start` | [*] as a target gives a start state | 16 | `m1-state/st-combo-door` |
| M1 | `st-star-is-root` | [*] inside a composite gives the diagram's own start and end | 3 | `m1-state/st-combo-order` |
| M1 | `st-star-label-is-id` | a start or end state's label is its id | 20 | `m1-state/st-combo-door` |
| M1 | `st-states-sorted` | states are listed by id | 50 | `m1-state/st-combo-door` |
| M1 | `er-always-identifying` | .. is read as identifying | 6 | `m1-er/er-card-mixed` |
| M1 | `er-cardinalities-swapped` | the two cardinalities of a relationship are swapped | 41 | `m1-er/er-alias` |
| M1 | `er-comment-dropped` | an attribute's comment is dropped | 6 | `m1-er/er-attribute-comment` |
| M1 | `er-comment-not-null` | an attribute without a comment has the comment "" | 16 | `m1-er/er-alias-with-body` |
| M1 | `er-empty-label-kept` | an empty label is "", not null | 1 | `m1-er/er-label-empty` |
| M1 | `er-entities-sorted` | entities are listed by id | 13 | `m1-er/er-alias-with-body` |
| M1 | `er-first-key-only` | only the first key of an attribute is kept | 4 | `m1-er/er-attribute-keys` |
| M1 | `er-label-is-id` | an entity's alias is not its label | 5 | `m1-er/er-alias` |
| M1 | `er-one-or-more-is-zero-or-more` | }| is read as zero or more | 11 | `m1-er/er-card-from-one-or-more` |
| M1 | `er-quoted-name-keeps-quotes` | a quoted entity name keeps its quotes | 3 | `m1-er/er-combo-library` |
| M1 | `er-second-body-replaces` | a second body replaces the attributes of the first | 1 | `m1-er/er-attributes-second-body` |
| M1 | `er-type-name-swapped` | an attribute's type and name are swapped | 18 | `m1-er/er-alias-with-body` |
| M1 | `er-zero-or-one-is-one` | |o is read as exactly one | 10 | `m1-er/er-card-from-zero-or-one` |
| M2 | `th-role-missing` | one generated element of the three types has no role | 1768 | `c-file/cl-annotation-body` |
| M2 | `th-role-twice` | two elements carry the same role | 1545 | `c-roles/cl-annotation-body` |
| M2 | `cl-direction-ignored` | a class diagram is always laid out TB | 8 | `c-direction/cl-combo-shop` |
| M2 | `cl-direction-reversed` | a class diagram is laid out against its direction | 68 | `c-direction/cl-annotations-several-classes` |
| M2 | `cl-abstract-not-italic` | an abstract member is not italic | 4 | `c-style/cl-combo-shapes` |
| M2 | `cl-aggregation-filled` | an aggregation's diamond is filled | 9 | `c-ends/cl-combo-shapes` |
| M2 | `cl-annotation-angles` | annotations are shown as <<text>> | 8 | `c-labels/cl-annotation-body` |
| M2 | `cl-annotations-not-shown` | a class's label leaves out its annotations | 8 | `c-labels/cl-annotation-body` |
| M2 | `cl-box-narrow` | a class box is narrower than its widest member | 61 | `c-size/cl-annotation-body` |
| M2 | `cl-cardinality-not-shown` | cardinalities are not drawn | 6 | `c-cardinality/cl-combo-shop` |
| M2 | `cl-classes-on-layer` | classes of a namespace are children of the layer | 7 | `c-children/cl-combo-shop` |
| M2 | `cl-classes-overlap` | two class boxes overlap | 144 | `c-overlap/cl-annotations-several-classes` |
| M2 | `cl-composition-hollow` | a composition's diamond is hollow | 12 | `c-ends/cl-combo-shop` |
| M2 | `cl-dependency-classic` | a dependency ends in a classic arrow | 40 | `c-ends/cl-blank-lines` |
| M2 | `cl-dotted-not-dashed` | a dotted relation is drawn solid | 13 | `c-lines/cl-annotations-several-classes` |
| M2 | `cl-extension-filled` | an extension's triangle is filled | 19 | `c-ends/cl-annotations-several-classes` |
| M2 | `cl-file-ends-swapped` | startArrow and endArrow are swapped | 63 | `c-ends/cl-annotations-several-classes` |
| M2 | `cl-lollipop-filled` | a lollipop's oval is filled | 2 | `c-ends/cl-rel-lollipop-left` |
| M2 | `cl-member-index-by-place` | member roles count attributes then methods, not source order | 18 | `c-labels/cl-layout-wide-member` |
| M2 | `cl-member-label-no-visibility` | a member's label leaves out its visibility | 23 | `c-labels/cl-annotation-body` |
| M2 | `cl-members-on-layer` | members are children of the layer | 25 | `c-children/cl-annotation-body` |
| M2 | `cl-members-over-label` | the first member lies over the class's label | 25 | `c-members/cl-annotation-body` |
| M2 | `cl-members-stacked` | members lie on top of one another | 17 | `c-members/cl-annotation-two` |
| M2 | `cl-methods-first` | methods lie above attributes | 15 | `c-members/cl-combo-shapes` |
| M2 | `cl-namespace-label-missing` | a namespace has no label | 7 | `c-labels/cl-combo-shop` |
| M2 | `cl-namespace-too-small` | a namespace's box does not contain its classes | 14 | `c-overlap/cl-combo-shop` |
| M2 | `cl-none-end-default` | an end without a mark gets draw.io's default arrow | 28 | `c-ends/cl-annotations-several-classes` |
| M2 | `cl-not-swimlane` | a class is a plain rectangle | 96 | `c-style/cl-annotation-body` |
| M2 | `cl-note-not-joined` | a note for a class has no edge to it | 7 | `c-notes/cl-combo-shapes` |
| M2 | `cl-note-over-class` | a note for a class lies on its class | 13 | `c-notes/cl-combo-shapes` |
| M2 | `cl-note-text-missing` | a note has no label | 9 | `c-labels/cl-combo-shapes` |
| M2 | `cl-relation-label-missing` | a relation has no label | 9 | `c-labels/cl-combo-shop` |
| M2 | `cl-relation-reversed` | a relation's source and target are swapped | 68 | `c-connect/cl-annotations-several-classes` |
| M2 | `cl-relation-unconnected` | a relation is not connected to its target | 68 | `c-connect/cl-annotations-several-classes` |
| M2 | `cl-static-not-underlined` | a static member is not underlined | 4 | `c-style/cl-combo-shop` |
| M2 | `st-direction-ignored` | a state diagram is always laid out TB | 9 | `t-direction/st-combo-order` |
| M2 | `st-direction-reversed` | a state diagram is laid out against its direction | 68 | `t-direction/st-classdef-class` |
| M2 | `st-bar-along` | a fork's bar lies along the direction | 4 | `t-shapes/st-combo-order` |
| M2 | `st-bar-hollow` | a fork's bar is not filled | 4 | `t-shapes/st-combo-order` |
| M2 | `st-bar-short` | a fork's bar is twice as long as thick | 4 | `t-shapes/st-combo-order` |
| M2 | `st-box-narrow` | a state's box is narrower than its label | 49 | `t-size/st-classdef-default` |
| M2 | `st-children-on-layer` | states of a composite are children of the layer | 18 | `t-children/st-combo-order` |
| M2 | `st-choice-not-rhombus` | a choice is a rectangle | 5 | `t-shapes/st-combo-order` |
| M2 | `st-composite-too-small` | a composite's box does not contain its states | 40 | `t-overlap/st-combo-order` |
| M2 | `st-descriptions-reversed` | a state's descriptions are drawn in reverse order | 3 | `t-descriptions/st-combo-player` |
| M2 | `st-description-last-missing` | the last of a state's several descriptions is not drawn | 3 | `t-descriptions/st-combo-player` |
| M2 | `st-descriptions-not-shown` | a state's descriptions are not drawn | 4 | `t-descriptions/st-combo-player` |
| M2 | `st-end-oval` | an end state is wider than tall | 16 | `t-shapes/st-combo-door` |
| M2 | `st-end-plain` | an end state is a single filled circle | 16 | `t-shapes/st-combo-door` |
| M2 | `st-file-label-is-id` | a state's label in the file is its id | 47 | `t-labels/st-combo-door` |
| M2 | `st-note-over-state` | a note lies on its state | 3 | `t-notes/st-combo-player` |
| M2 | `st-note-text-missing` | a note has no label | 13 | `t-labels/st-combo-door` |
| M2 | `st-note-wrong-side` | a note lies on the other side of its state | 13 | `t-notes/st-combo-door` |
| M2 | `st-start-hollow` | a start state is not filled | 19 | `t-shapes/st-combo-door` |
| M2 | `st-start-not-ellipse` | a start state is a rectangle | 19 | `t-shapes/st-combo-door` |
| M2 | `st-start-oval` | a start state is wider than tall | 19 | `t-shapes/st-combo-door` |
| M2 | `st-state-not-rounded` | a state has square corners | 73 | `t-shapes/st-classdef-class` |
| M2 | `st-states-overlap` | two states overlap | 146 | `t-overlap/st-classdef-class` |
| M2 | `st-transition-label-missing` | a transition has no label | 12 | `t-labels/st-combo-door` |
| M2 | `st-transition-unconnected` | a transition is not connected to its target | 73 | `t-connect/st-classdef-class` |
| M2 | `er-direction-ignored` | an ER diagram is always laid out TB | 6 | `e-direction/er-combo-library` |
| M2 | `er-direction-reversed` | an ER diagram is laid out against its direction | 46 | `e-direction/er-alias` |
| M2 | `er-attribute-label-no-comment` | an attribute's label leaves out its comment | 6 | `e-labels/er-attribute-comment` |
| M2 | `er-attribute-label-no-keys` | an attribute's label leaves out its keys | 7 | `e-labels/er-attribute-keys` |
| M2 | `er-attributes-on-layer` | attributes are children of the layer | 18 | `e-children/er-alias-with-body` |
| M2 | `er-attributes-over-label` | the first attribute lies over the entity's label | 18 | `e-attributes/er-alias-with-body` |
| M2 | `er-attributes-reversed` | attributes lie in reverse order | 11 | `e-attributes/er-attribute-comment` |
| M2 | `er-attributes-stacked` | attributes lie on top of one another | 11 | `e-attributes/er-attribute-comment` |
| M2 | `er-box-narrow` | an entity's box is narrower than its widest attribute | 36 | `e-size/er-alias` |
| M2 | `er-entities-overlap` | two entity boxes overlap | 90 | `e-overlap/er-alias` |
| M2 | `er-file-ends-swapped` | startArrow and endArrow are swapped | 41 | `e-ends/er-alias` |
| M2 | `er-file-label-is-id` | an entity's label in the file is its id | 5 | `e-labels/er-alias` |
| M2 | `er-keys-spaced` | keys are joined by a comma and a space | 4 | `e-labels/er-attribute-keys` |
| M2 | `er-not-dashed` | a relationship that is not identifying is drawn solid | 6 | `e-lines/er-card-mixed` |
| M2 | `er-one-is-plain` | exactly one is drawn as ERone | 47 | `e-ends/er-alias` |
| M2 | `er-relationship-label-missing` | a relationship has no label | 45 | `e-labels/er-alias` |
| M2 | `er-relationship-unconnected` | a relationship is not connected to its target | 47 | `e-connect/er-alias` |
| M2 | `er-zero-many-is-one-many` | zero or more is drawn as ERoneToMany | 37 | `e-ends/er-alias` |
| M3 | `th-unsupported-is-parse` | syntax of the three types that is not built is a parse error | 19 | `m3-syntax/un-cl-backtick-in-relation` |
| M3 | `th-markdown-drawn` | a Markdown string is accepted in the three types | 6 | `m3-syntax/un-cl-markdown-label` |
| M3 | `cl-unclosed-body-accepted` | a class body that is never closed is accepted | 1 | `m3-parse/no-cl-unclosed-body` |
| M3 | `cl-backtick-accepted` | a backtick name is accepted | 2 | `m3-syntax/un-cl-backtick-in-relation` |
| M3 | `cl-nested-namespace-accepted` | a namespace inside a namespace is accepted | 1 | `m3-syntax/un-cl-namespace-nested` |
| M3 | `st-unclosed-note-accepted` | a block note that is never closed is accepted | 1 | `m3-parse/no-st-unclosed-note` |
| M3 | `st-concurrent-accepted` | a concurrency divider is accepted | 1 | `m3-syntax/un-st-concurrent` |
| M3 | `st-deep-accepted` | composites nested past 64 are accepted | 1 | `m3-syntax/un-st-nested-65` |
| M3 | `st-panic-when-deep` | composites nested past 64 make the parser panic | 4 | `m3-syntax/un-st-nested-65` |
| M3 | `er-words-accepted` | cardinalities written as words are accepted | 5 | `m3-syntax/un-er-words-both` |
| M3 | `er-attribute-no-name-accepted` | an attribute without a name is accepted | 1 | `m3-parse/no-er-attribute-no-name` |

For an M4 fault the count is over the cases that share runs with the area it is seeded
for.

Against the skeleton on `main` at the time of writing (both types refuse with "not
built yet") the run is 249 of 3312: the robustness cases and the refusals the shared
reader already makes pass, which shows the driver works on the real command line and
nothing about the parsers.
