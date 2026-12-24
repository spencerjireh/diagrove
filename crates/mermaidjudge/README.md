# diagrove-mermaidjudge

The black-box judge for Mermaid support: rows M1 to M3 of `docs/specs/12-evals.md`
("Mermaid"). It runs `diagrove mermaid <file> --structure` and
`diagrove mermaid <file> -o out.drawio` and judges what they print, write and exit with
against `docs/specs/06-mermaid.md` ("Contract (M5, first round)"). Every case names the
sentence it checks (`run --list-cases` prints them).

It was written from 06 and 12-evals alone (decision D18). Of the product it read only
the shared types and the command line (`crates/mermaid/src/structure.rs`, `source.rs`,
`lib.rs`, `crates/cli/src/mermaid.rs`); it does not read the flowchart or sequence
parsers or `crates/layout`. It reads the written file with `diagrove-compat-drawio` and
`diagrove-model`, takes element bounds and edge routes from `diagrove-scene` and label
sizes from `diagrove-text`.

## Running it

Against the product at integration (2026-12-24): 3268 of 3312 on first contact, 3312 of
3312 after the fixes. When the suite was written the parsers did not exist, so its
author had only run it against the reference stub.

```bash
cargo build --release -p diagrove-cli -p diagrove-mermaidjudge
target/release/diagrove-mermaidjudge run --diagrove target/release/diagrove
```

| Option | Default | |
|---|---|---|
| `--diagrove <path>` | required | the binary to judge |
| `--corpus <dir>` | `corpus/judge/mermaid` | the sources and expected structures |
| `--out <dir>` | `parity-out/mermaid` | reports, and under `work/` what each case wrote |
| `--only <text>` | all | a group (`M1`), an area (`f-direction`) or part of a case name |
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

## What is not judged

- Likeness to upstream's picture (12-evals M2 as first written): this round judges the
  contract's layout rules, not upstream's SVG.
- How good a layout is beyond the rules: edge crossings, routes around nodes, spacing,
  label placement on edges, the look of actors, frames, activation bars and notes.
- The wording of error messages, and `message` beyond being a non-empty string.
- Memory use ("out of proportion" is judged by time alone).
- `click`, `title`, `accTitle`, `accDescr`, theme and config: accepted sources use them
  and M1 holds that they change nothing, nothing more.
- The library API, the editor, live blocks (12-evals M3 "keeps its last good
  geometry"): the judge drives the command line only.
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

## The judge judged

`src/stub` is a reference implementation, not recorded output: a second parser for
both diagram types, written from the contract, and a small layout that writes a real
`.drawio` file through `diagrove-compat-drawio`. `diagrove-mermaidjudge mermaid` has
the command line of `diagrove mermaid` and the judge runs it as a child process, the
way it runs the product. It passes every case. The environment variable
`DIAGROVE_MERMAIDJUDGE_FAULT` turns on one of 120 seeded faults, each bending one
rule; each is caught by at least one case of its own group.

`cargo test -p diagrove-mermaidjudge` runs the control on every case, each fault until
the first case of its group that catches it, and checks the corpus against the
recorded upstream answers. `run --seeded-faults` runs each fault on every case of its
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

Against the skeleton on `main` at the time of writing (both types refuse with "not
built yet") the run is 249 of 3312: the robustness cases and the refusals the shared
reader already makes pass, which shows the driver works on the real command line and
nothing about the parsers.
