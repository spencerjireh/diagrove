# 12 Evals

Status: draft

This is the verification plan for the whole product. It says, stage by stage, what is
verified, by which eval, against what oracle, with which metric, and where the gate will
sit. [11-testing-and-parity](11-testing-and-parity.md) describes the reference
environment and the corpus; this spec is the authority on how results are scored.

Covers D17 to D21 (00-overview).

Every gate below reads "threshold to be set after baseline". Thresholds are set by the
project owner from measured baselines (D20), recorded here with the date and the
baseline they came from. No pass percentage in this spec is a target until that has
happened. Numbers decide pass or fail; the gallery exists for a person to review what
the numbers say (D21).

## Standing rules

**EV1 Builder and judge are separate (D18).** Whoever builds a feature does not author the
files that judge it. Judging files live in `corpus/judge/` and are written without sight
of the implementation; a builder works against `corpus/unit`, `corpus/feature` and
`corpus/real`, and is scored on files it has not seen. The same applies to the
measurement itself: a change to the diff, its thresholds or the known-failures list is
reviewed apart from any renderer change, and a renderer change never edits them to turn
a result green. The scorecard is rerun independently before a change is merged.
The viewer's judging files are the folders `labels/`, `shapes/`, `edges/`, `containers/`,
`shapes2/`, `images/`, `edges2/`, `paint/`, `sketch/` and `plain-labels/`
(`corpus/judge/README.md` says what each judges).

**EV2 Coverage is counted only on passing tests (D19).** A feature is covered only if

1. a file that isolates it passes the strict diff, and
2. at least one real or external page that uses it passes the strict diff.

A feature that is implemented, drawn and looks right is not covered until both hold.
Total coverage and frequency-weighted coverage are both reported (see Scorecard).

**EV3 Failures are listed, not tolerated.** The diff is never loosened to keep a page
green. Pages that fail are named in `eval/known-failures.tsv` and the gate is that
exactly those pages fail (see Known failures).

**EV4 Where there is no oracle, properties are tested.** Each such eval below names its
invariants.

## Stages

| Stage | Milestone | State |
|---|---|---|
| Viewer | M1 | Evals implemented, except where noted |
| Single-user editor | M2 | Round trip of unedited files (E1, E2) and of edited files against draw.io (E6, and E3 at model level) implemented; pointer interactions against draw.io (the document half of E4, E3 at gesture level for pointer and key input) implemented; E4's interface state and picture, and E5, specified only |
| Accounts and permissions | M3 | Judge built (EV-30), proven on a reference stub with seeded faults; not yet run against the server |
| Collaborative editor with server | M3 | Specified against the 08 sync contract (2026-12-21). EV-31 editor judge built (`crates/editorjudge`), proven on a reference client with seeded faults; not yet run against the editor's sync client. EV-19 protocol judge built (`crates/syncjudge`), proven on a reference stub with seeded faults; not yet run against the server |
| Agent API | M4 | Being built |
| Mermaid | M5 | Specified only |
| Excalidraw import and export | M6 | Judge built (X1, X3, X4, X5; `crates/excalidrawjudge`), proven on a stand-in with seeded faults (694 of 694 caught); against the built import and export 14522 of 14522 (2026-12-30, third round). The fourth round (shapes as images, M6-9) brings the suite to 15689 cases; the export on `main` of that day, which still writes rectangles, passes 13590 of them. X2 is not built |

## Viewer

| ID | What is verified | Eval | Oracle | Metric | Gate |
|---|---|---|---|---|---|
| V1 | A page renders as draw.io renders it | Strict diff over the `unit`, `feature`, `real` and `judge` tiers | draw.io's own PNG export of the same file (reference environment, 11) | Pages passing; mean strict score; shape and text scores | Known-failures list holds on `unit`, `feature`, `real`. Pass share per tier: threshold to be set after baseline |
| V2 | The same on files nobody wrote for Diagrove | Strict diff over the `external` tier and, locally, `private` | As V1 | As V1 | Threshold to be set after baseline. Never run in CI: the files are not redistributed |
| V3 | The diff itself catches what it must | Seeded-defect suite (`crates/cli/tests/seeded_defects.rs`) | Known answer: each pair differs by one deliberate defect | Defects flagged; unmodified pairs passing | Every defect flagged except those listed as undetectable; every unmodified pair passes. Runs in `cargo test` |
| V4 | Features are covered | Coverage rule EV2 over `eval/features.tsv`, weighted by `eval/census.tsv` | Feature inventory extracted from upstream source; census of the external corpus | Features covered over features listed; the same weighted by cells | Threshold to be set after baseline |
| V5 | No input crashes or hangs the renderer | Every external-corpus file is imported and rendered under a time limit | None needed: the property is "returns a render or an error within the limit, and never panics" | Files crashing; files over the limit | Zero crashes and zero hangs; time limit to be set after baseline |
| V6 | Parsers survive hostile input | Fuzzing of the `.drawio` XML reader, the style-string parser and the HTML subset parser | None. Invariants: no panic, no unbounded memory or time; `parse(print(parse(x))) == parse(x)` for style strings; an imported document's pages and cells are reachable from its root | Crashes found per fuzzing hour; corpus coverage | No known crash open; fuzzing budget to be set after baseline |
| V7 | Rendering is fast enough | Benchmarks over the stress tier and the largest external files | Earlier runs of the same benchmark on the same machine class | Import, scene build and raster time per page; peak memory | Regression limit against the baseline: threshold to be set after baseline |
| V8 | Rendering is deterministic | The same file rendered on macOS, Linux and WASM, and twice on each | The first render | Byte-identical PNG and SVG | Zero differing pages |
| V9 | The interactive canvas matches the CPU render | wgpu render of each corpus page compared with the CPU PNG | The CPU PNG, itself scored by V1 | Strict diff | Threshold to be set after baseline. Not measurable until the wgpu backend exists |

V1 to V4 are implemented by this spec's machinery. V5 to V8 are built by their own
harnesses and reported next to the scorecard until they feed into it; the scorecard
lists them as "not measurable yet" from its own point of view.

## Strict diff

Implemented in `crates/parity/src/strict.rs`. The earlier tolerant diff
(`crates/parity/src/diff.rs`) forgave any difference that had a matching colour within
one pixel, so a one-pixel shift, a missing bold face or a missing gradient could pass.
It is still computed and reported as "tolerant", so the two can be compared; it gates
nothing.

Both images are composited on white. If the sizes differ the page fails; the score is
still computed, with the smaller image padded with white at the right and bottom.

### Text regions

The renderer under test says where it drew label glyphs: `Scene::label_items` indexes
the display-list items that are label glyphs, and the runner renders those alone
(`Scene::labels_only`). Every pixel within 3 px of a glyph pixel is text; connected
groups of such pixels are text regions. Everything else is non-text. Two consequences
are intended: a label the renderer did not draw has no region, so the reference's glyphs
there count as missing shapes; and a label drawn in the wrong place leaves the
reference's glyphs outside its region.

### Non-text pixels

For a pixel, `d` is the largest per-channel difference between the two images (0 to 255).

- `d <= 2`: equal.
- Otherwise the pixel is *differing*. Differing pixels are grouped by 8-connectivity.
- A differing pixel is **hard** if `d > 96`, or if its group is unbalanced: the net
  signed difference over the group, `max over channels |sum(reference - ours)| / 255`,
  exceeds 2.0.

The balance test is what separates anti-aliasing from defects. Two rasterisers spread
the same coverage over neighbouring pixels differently, which moves ink between
neighbours and sums to nothing; measured on curves, strokes and rotated shapes, groups
of this kind carry a net difference of at most 1.5 fully differing pixels. A recolour,
a wider stroke, a missing gradient or shadow adds or removes ink, and the group carries
its whole weight.

*Content* pixels are non-text pixels that are not white in at least one image, or are
hard.

```
shape_score = 1 - sum over hard pixels (d / 255) / content pixels      (1 if no content)
```

The non-text part passes when the largest 8-connected group of hard pixels is at most 4
pixels and hard pixels are at most 0.1% of content pixels.

### Text

Glyph pixels from two text rasterisers never line up, so text is compared by where its
ink is. For each text region, in each image:

- the background is the most frequent colour in the region;
- a pixel's ink is its largest per-channel distance from that background, over 255;
- the column profile is the ink summed down each column, the row profile the ink summed
  along each row, each smoothed with a 3-wide mean.

```
profile mismatch   = sum |p_reference - p_ours| / (sum p_reference + sum p_ours)
region mismatch    = max(column profile mismatch, row profile mismatch)
ink ratio          = ink in ours / ink in the reference
```

A region passes when the two backgrounds are equal (within 2 per channel), the region
mismatch is at most 0.075, and the ink ratio is within 1.12 either way. Measured between
Diagrove and draw.io on correctly placed text, the column mismatch is 0.02 to 0.05 and
the ink ratio 0.92 to 1.07; a label moved by one pixel measures 0.12 to 0.14, bold
drawn regular an ink ratio of 0.69.

```
text_score = sum over regions (1 - region mismatch) * ink / sum over regions ink
```

where a region's ink is the ink in both images together. A page without text regions has
no text score.

### Page result

```
score = shape_score                       when the page has no text regions
score = (shape_score + text_score) / 2    otherwise
```

A page passes when the sizes are equal, the non-text part passes and every text region
passes. A reference compared with itself, and a Diagrove render compared with a second
Diagrove render, score 1 and pass.

The score is for ranking and for tracking movement over time. It is not linear in
visible damage: a page that is wrong everywhere still scores well above 0, because
matching background and coincident ink count in its favour.

### What the strict diff cannot see

- A shape moved by less than about half a pixel.
- One letter replaced by another of similar width and weight (seeded defect
  `label-one-letter`). Text is compared by ink distribution, not by glyph.
- A colour difference of 2 or less per channel.
- Anything inside a text region that is not ink against the region's background, for
  example a thin line crossing a label.
- Differences that only show at another scale. References are rendered at scale 1.

## Seeded defects

`eval/seeded/` holds `base.drawio` and one copy per deliberate defect (listed in
`eval/seeded/manifest.tsv`), each rendered by real draw.io. The suite compares the
base's reference with each defect's reference, so both sides come from one rasteriser
and the only difference is the defect; where Diagrove can express the defect, it also
compares Diagrove's render of the base with Diagrove's render of the defect.

It asserts that every defect is flagged, that unmodified pairs pass with score 1, and
that the defects named in `KNOWN_UNDETECTED` are still undetected, so that list cannot
go stale. Thresholds of the strict diff may only change together with this suite.

| Defect | Strict diff | Tolerant diff |
|---|---|---|
| Bold label drawn regular | caught | missed |
| Font size 12 to 13, 12 to 11 | caught | missed |
| One letter of a label changed | **missed** | missed |
| Label colour #000000 to #333333 | caught | missed |
| Label removed | caught | missed |
| Label moved 1 px right, 2 px right, 1 px down | caught | missed |
| Shape moved 1 px right | caught | caught |
| Shape moved 2 px right, 1 px down | caught | missed |
| Gradient removed | caught | caught |
| Shadow removed | caught | missed |
| Stroke width 1 to 2 (shape, edge) | caught | missed |
| Dash pattern 8 8 to 8 4; dashed drawn solid | caught | missed |
| Fill colour changed by 8, by 3 per channel | caught | missed |
| Stroke colour changed by 16 per channel, darker and lighter | caught | missed |
| Arrowhead removed | caught | missed |
| Sharp corners rounded | caught | missed |

24 defects: 23 caught, 1 listed as undetectable. The tolerant diff catches 2.

## Known failures

`eval/known-failures.tsv` has the header `tier`, `case`, `reason` and one line per page
that fails the strict diff in a gated tier (`unit`, `feature`, `real`).

```bash
cargo run --release -p diagrove-cli -- parity corpus/unit --known-failures eval/known-failures.tsv
```

The command succeeds when exactly the listed pages of that tier fail. It fails when

- a page fails that is not listed (a regression),
- a listed page passes (remove it from the list in the same change), or
- a listed page is no longer measured.

`--update-known-failures` rewrites the tier's entries from the run. It is for the change
that introduces or tightens a diff, or that deliberately delists fixed pages; using it to
absorb a regression is a violation of EV1 and shows in review as added lines.

## Scorecard

```bash
cargo run --release -p diagrove-cli -- scorecard
```

Runs every tier present under `corpus/` (`unit`, `feature`, `real`, `judge`, `external`,
`private`) and writes, under `parity-out/`:

- `<tier>/summary.json`, `<tier>/gallery.html`, `<tier>/report.html` and the images;
- `scorecard-YYYY-MM-DD.json` and `scorecard.json`: the machine-readable result;
- `scorecard.html`: tiers, coverage, history, later-stage evals, every feature.

The round trip (E1, E2) is a row of its own. The scorecard runs the round-trip harness
over `corpus/judge/roundtrip` with the build's own `diagrove convert`, or with the
command given as `--roundtrip-converter`, and reports files clean and the pass count of
each check; `--roundtrip-drawio` adds the `drawio` check. The results are under
`roundtrip/`. With no converter the row is listed under what is not measurable yet. The
row's numbers go to the history as `roundtrip.files`, `roundtrip.clean` and
`roundtrip.<check>_pass`.

The edited-document round trip (E6) is a row of the same kind: `--edits-editor`,
`--edits-drawio`, results under `edits/`, history as `edits.cases`, `edits.clean` and
`edits.<check>_pass`, and "not measurable yet" when the build has no `diagrove apply` and
no editor command is given.

It appends the run to `eval/history.tsv` (`date`, `commit`, `metric`, `value`; one line
per number), which is committed so runs can be compared over time; `--no-history` skips
that. Numbers from `external` and `private` are counts only; no file content is recorded.

### Coverage inputs

- `eval/features.tsv`: header `kind`, `name`, `source`. The inventory of draw.io's
  features, extracted from upstream source. Kinds: `shape`, `style-key`, `edge-style`,
  `perimeter`, `marker`.
- `eval/census.tsv`: header `kind`, `name`, `files`, `pages`, `cells`. How often each
  feature occurs in the external corpus.

Both are optional. Without the inventory, the feature list is only what the corpus files
use, which overstates total coverage; without the census, weights are cells counted over
the run's real and external pages. The scorecard says which applies.

The features a page uses are read from its cells: the `shape=` value or first bare style
token (a vertex that names neither is a `rectangle`, an edge a `connector`), every style
key, and the values of `edgeStyle`, `perimeter`, `startArrow` and `endArrow` (an edge
without `endArrow` uses `classic`).

### Coverage rule in detail

- The universe is the inventory, plus any feature in the census or on a real or external
  page that the inventory does not list (reported as "not in inventory").
- **Isolating file.** A tier may state which of its files isolates which feature in
  `corpus/<tier>/isolates.tsv` (header `kind`, `name`, `file`). Otherwise it is inferred
  for the `unit` and `judge` tiers: a file isolates, within each kind, the feature it
  uses that the fewest files of its tier use (ties included), unless more than half of
  the tier's files use it. A file passes when all its pages pass.
- **In use.** A page of the `real` or `external` tier that uses the feature and passes.
- `covered = isolating file passes AND a page in use passes`.
- `coverage = covered features / features`.
- `weighted coverage = cells of covered features / cells of all features`.

Each feature is reported as covered, isolated only, in use only, failing, or untested.

## Gallery

`parity-out/<tier>/gallery.html` shows every page of a tier, worst first: draw.io's
render on the left, Diagrove's on the right, then the difference image (red: hard
non-text pixels; orange: a text region that differs; blue outline: a text region that
matches), the scores, the reason for failing and the renderer's own notes. It is a
static page with no script, for a person to skim.

## Single-user editor

| ID | What is verified | Eval | Oracle | Metric | Gate |
|---|---|---|---|---|---|
| E1 | A file survives open and save | Round-trip harness, checks `xml` and `idempotent`, over `corpus/judge/roundtrip` (implemented, see Round-trip harness) | The input file | Files with any difference; differences by class (core, passthrough) and kind | Zero core differences; threshold for passthrough to be set after baseline |
| E2 | A saved file is still the same diagram in draw.io | Round-trip harness, check `drawio`: real draw.io renders the converted file, compared with the original's reference (implemented) | draw.io's render of the original | Files whose every page is pixel-identical | Threshold to be set after baseline |
| E3 | Edits produce what draw.io would produce | Scripts applied in both editors, then XML comparison and render comparison. Model level: implemented as E6's harness. Gesture level: implemented for pointer and key events (see Pointer interactions against draw.io); clipboard, text and checkpoints specified (see Edit behaviour against draw.io) | draw.io driven headlessly through the same script | Cases, later checkpoints, matching | Threshold to be set after baseline |
| E4 | The interface behaves | Document half: `diagrove interactions` over `corpus/judge/interact`, checks `edit`, `outside`, `drawio` (implemented, see Pointer interactions against draw.io). Interface state and picture: interaction tests driving the built WASM app with real input events (specified, see Interaction tests) | draw.io's document for the same gestures; judge-written interface state; the verified renderer's picture | Steps passing | Threshold to be set after baseline |
| E5 | Editing is sound for any sequence | Property tests over random operation sequences (specified only) | None. Invariants: undo then redo restores the document exactly; undoing everything restores the opened file byte for byte on export; every edge terminal names an existing cell or is a free point; the parent relation is a tree; export then import is the identity on the model | Counterexamples found | Zero open counterexamples |
| E6 | An edited file is the edited diagram in draw.io, and nothing else changed | `diagrove edits` over `corpus/judge/edits`, checks `edit`, `outside`, `drawio`, `rejected` (implemented, see Edited-document round trip) | draw.io's own result for the same edit on the same file; the source file for everything the edit does not touch | Cases clean; pass count per check; differences inside and outside the edit by class | Zero `outside` and zero `rejected` failures; threshold for `edit` and `drawio` to be set after baseline |

### Round-trip harness

```bash
cargo run --release -p diagrove-cli -- roundtrip corpus/judge/roundtrip
```

`diagrove roundtrip <dir>` runs a converter over every `.drawio` file under `<dir>`:
import, then export, no edits. The converter is a parameter. Without `--converter` it is
the build's own `diagrove convert <in> -o <out>`; with `--converter "<command>"` it is
that command, where `{in}` and `{out}` stand for the two paths and a command naming
neither gets `{in} -o {out}` appended. The harness never looks inside the converter, and
a converter that fails or exceeds `--timeout` (60 s) fails every check for that file.

Four checks, reported separately per file and in total:

| Check | Passes when | Needs |
|---|---|---|
| `xml` | The converted file is equivalent to the original (Round-trip equivalence) | Nothing |
| `drawio` | Real draw.io renders every page of the converted file to exactly the pixels of the original's committed reference (`X.ref.png`, `X.pN.ref.png`); a page draw.io renders on one side only fails | `--drawio`: Docker and the reference environment (11). The converted files are rendered with `scripts/reference/render.sh`, rerun while the export server is still filling gaps |
| `diagrove` | Diagrove renders every page of both files to the same PNG bytes, and a page that fails to render fails the same way | Nothing |
| `idempotent` | Converting the converted file gives the same bytes again | Nothing |

A check that cannot be made for a file is reported as not run, with the reason, and is
counted in neither column: `drawio` without `--drawio`, `diagrove` when Diagrove cannot
read the original or it has no page to render, `drawio` when draw.io renders no page of
the original. A file is clean when every check that ran passed. The exit status is 0
only if every file is clean.

`drawio` is exact pixel equality, not the strict diff: the two renders come from the
same program in the same container, so any difference is a difference in the file.
Rendering the unchanged judging files a second time and comparing with the committed
references is the control for this (see Detection).

Output, under `--out` (default `parity-out/roundtrip`): `table.txt` (one row per file,
also printed), `summary.json` (totals per check, every file, every difference with its
class, kind and path), `report.html` in the style of the parity report (failing files
first, each difference named, both draw.io renders side by side where they differ),
and the converted files under `converted/` and `again/`.

### Round-trip equivalence

This is the definition 04-drawio-compat's round-trip guarantee refers to. Two files are
equivalent when, after parsing both as XML and decoding compressed pages, the two trees
are the same except for spelling. The comparison is in
`crates/parity/src/roundtrip/xml.rs`; it is written from the file format and calls
nothing in Diagrove's importer.

May differ (lexical form):

- attribute order within an element;
- quote characters, and how a character is spelled: literally, as a predefined entity,
  or as a decimal or hexadecimal character reference. A literal tab or line break in an
  attribute is a space after XML's own attribute-value normalisation, so it equals a
  space and does not equal `&#9;` or `&#xa;`;
- `<a/>` against `<a></a>`;
- whitespace-only text directly inside an element of the format's vocabulary (`mxfile`,
  `diagram`, `mxGraphModel`, `root`, `mxCell`, `mxGeometry`, `mxPoint`, `mxRectangle`,
  `Array`, `UserObject`, `object`), and inside any other element that has child
  elements and no other text;
- the XML declaration, a byte-order mark, line endings outside attribute values;
- for a compressed page, the base64 and deflate bytes and whitespace around the
  payload: only the decoded XML is compared;
- namespace prefixes, when the namespace and local name are the same;
- how a number is written in a numeric attribute (`x`, `y`, `width`, `height` of
  `mxGeometry` and `mxRectangle`; `x`, `y` of `mxPoint`; `dx`, `dy`, `gridSize`,
  `pageScale`, `pageWidth`, `pageHeight` of `mxGraphModel`), when both spellings are
  plain decimals and denote the same 64-bit float: `40`, `40.0` and `4e1` are equal;
  `0.1` and `0.10000000149011612` are not. The report counts these as respelled
  numbers.

May not differ:

- which elements exist, and their order among siblings. Cell order is z-order and page
  order is the tab order, and unknown elements keep their place;
- which attributes an element has. An attribute that is present and empty is not the
  same as an absent one (`value=""`, `style=""`), and writing out a default that the
  file left unsaid (`vertex="0"`, `relative="0"`) is a difference;
- every attribute value outside the numeric ones above, character for character after
  entity decoding: `value` (including leading, trailing and repeated spaces, and markup
  as written), `style` (key order, repeated keys, empty segments, a final separator or
  its absence, unknown keys, letter case), ids, page names, wrapper properties;
- whether each page is stored plain or compressed. 04 lists compression among the
  things normalised: the bytes of a compressed payload are, the choice of form is not,
  because a team that keeps files plain for version control, or compressed for size,
  made that choice in the file;
- comments and processing instructions, including their position;
- elements and attributes the format does not define, and text inside such elements.

Each difference has a class. **Core**: data draw.io reads, that is anything in a
vocabulary element's known attributes, any wrapper attribute (all of them are custom
properties draw.io shows), the existence and order of vocabulary elements, and the page
form. **Passthrough**: attributes and elements the format does not define, comments,
processing instructions and text. E1's gate is on core; passthrough is measured and its
threshold is set after baseline.

### Judging files

`corpus/judge/roundtrip/`: 150 files, 199 pages with a reference, each built so that a
careless import-then-export loses something, plus 13 whole diagrams. `manifest.tsv`
names per file what must survive; `README.md` lists the groups. They were written from
the file format and from draw.io's behaviour by a session that did not build the
exporter (EV1). Three facts about draw.io found while rendering them shaped the files:

- any text inside a plain `diagram` element, even next to an `mxGraphModel`, makes
  draw.io treat the page as a compressed payload and fail to open it, so files with
  text in unknown elements keep that text outside `diagram` or inside a compressed page;
- the export server fails on a page whose id is not ASCII;
- an empty page renders to a small blank image, and has a reference.

The four files in `eval/fixtures/roundtrip/` are the samples this eval was first
sketched with. They stay as fixtures a builder may use; the judging files are the ones
above.

The directory holds `.no-viewer-parity`. `diagrove parity` and the scorecard skip a
subdirectory holding that file when they measure a tier above it, so the judge tier's
viewer numbers are those of the viewer judging files alone; many round-trip files use
scripts and fonts the reference container resolves by fallback, which would measure the
container and not the renderer.

### Detection

`crates/parity/src/roundtrip/seeded.rs` holds rewrites of a `.drawio` file as text,
each a mistake an exporter could make. `diagrove roundtrip <dir> --seeded-losses` runs
each as the converter over every file it changes, and
`crates/parity/tests/roundtrip_seeded.rs` asserts in `cargo test`, over the committed
judging files, that

- the identity converter passes `xml`, `diagrove` and `idempotent` on every file;
- every loss is flagged by `xml` on every file it applies to, and applies to at least
  one file;
- every tolerated rewrite (a change of spelling only) passes on every file.

Measured on the 150 judging files. Each cell is files flagged of files the rewrite
applies to. `xml` and `diagrove` are over every file a rewrite applies to. `drawio` is
over a sample of two files per rewrite (`--seeded-losses --drawio --sample 2`), because
each needs a render through the reference environment; it is an indication, not a rate.

```text
Seeded losses: every one must be flagged by the xml check.
rewrite                        files  xml flags  diagrove flags  drawio flags (sample)
drop-unknown-attribute             9      9 / 9          0 / 9                  0 / 2
reorder-cells                    150  150 / 150        6 / 149                  1 / 2
drop-last-cell                   149  149 / 149      143 / 149                  2 / 2
compressed-to-plain               18    18 / 18         0 / 18                  0 / 2
plain-to-compressed              137  137 / 137        1 / 136                  0 / 2
trim-value                         4      4 / 4          3 / 4                  0 / 2
collapse-value-spaces              4      4 / 4          3 / 4                  0 / 2
newline-written-literally          8      8 / 8          3 / 8                  0 / 2
double-escape                     30    30 / 30        27 / 30                  1 / 2
unescape-once                     13    13 / 13         2 / 13                  0 / 2
truncate-long-value                2      2 / 2          0 / 2                  0 / 2
sanitise-html                      1      1 / 1          0 / 1                  0 / 1
tidy-html                          1      1 / 1          0 / 1                  0 / 1
drop-empty-value                  64    64 / 64         0 / 64                  0 / 2
normalise-style                    8      8 / 8          1 / 8                  0 / 2
sort-style-keys                  147  147 / 147        2 / 147                  0 / 2
drop-unknown-style-key             8      8 / 8          0 / 8                  0 / 2
lowercase-colours                 35    35 / 35         0 / 35                  0 / 2
drop-wrapper-property             19    19 / 19         0 / 19                  0 / 2
drop-wrapper-link                  5      5 / 5          0 / 5                  0 / 2
object-to-userobject              15    15 / 15         0 / 15                  0 / 2
unwrap-wrapper                    23    23 / 23         0 / 23                  0 / 2
renumber-ids                     149  149 / 149        0 / 149                  0 / 2
round-coordinate                  13    13 / 13         8 / 13                  2 / 2
coordinate-through-f32             8      8 / 8          1 / 8                  2 / 2
write-default-attribute           87    87 / 87         0 / 87                  0 / 2
drop-empty-element                 5      5 / 5          1 / 5                  1 / 2
drop-comment-adjacent-element      2      2 / 2          2 / 2                  2 / 2
drop-comment                       2      2 / 2          0 / 2                  0 / 2
drop-processing-instruction        1      1 / 1          0 / 1                  0 / 1
drop-unknown-element               7      7 / 7          0 / 7                  0 / 2
trim-unknown-text                  1      1 / 1          0 / 1                  0 / 1
touch-modified                   142  142 / 142        0 / 141                  0 / 2
drop-file-attribute              148  148 / 148        0 / 147                  0 / 2
drop-model-attribute             149  149 / 149        0 / 148                  0 / 2
trim-page-name                     1      1 / 1          0 / 1                  0 / 1
reorder-pages                     18    18 / 18        18 / 18                  2 / 2
drop-last-page                    18    18 / 18        18 / 18                  2 / 2

Tolerated rewrites: none may be flagged by the xml check.
rewrite                        files  xml flags  diagrove flags  drawio flags (sample)
reorder-attributes               150    0 / 150        0 / 149                  0 / 2
strip-formatting                 148    0 / 148        0 / 147                  0 / 2
indent-with-tabs                 150    0 / 150        0 / 149                  0 / 2
respell-numbers                  137    0 / 137        0 / 137                  0 / 2
respell-entities                  47     0 / 47         0 / 47                  0 / 2
explicit-end-tags                137    0 / 137        0 / 136                  0 / 2
recompress                        18     0 / 18         0 / 18                  0 / 2
toggle-xml-declaration           150    0 / 150        0 / 149                  0 / 2
```

As the control for `drawio`, the identity converter with `--drawio` passes 150 of 150
files: draw.io renders an unchanged file to exactly the committed reference pixels.

What the harness cannot detect:

- A converter that copies its input. It passes everything and has shown nothing about
  import or export. E6 exists for this: an edit cannot be copied.
- Anything the equivalence allows: attribute order, formatting whitespace, entity and
  character-reference spelling, the XML declaration, a byte-order mark, a DOCTYPE,
  namespace prefixes and unused namespace declarations, the bytes of a compressed
  payload, and a number respelled to the same float. If a consumer depends on one of
  these, it is not protected.
- A loss in a construct no judging file contains. The seeded-loss test proves the
  harness sees a kind of loss, not that the files exercise every place it can occur.
- A change to how draw.io behaves that does not change its picture, when the XML check
  is not consulted: `drawio` sees one static render per page, so it does not see
  tooltips, links, custom properties, hidden layers' content, collapsed groups'
  children, locked state or anything else that only matters on interaction. The table
  shows how few losses the render checks flag. `xml` is the check that carries E1.
- A difference in pages draw.io does not render. The check then says not run.
- `diagrove` sees only what Diagrove draws, and passes when both renders are wrong in the
  same way.
- `idempotent` compares the second conversion with the first, not with the original: a
  converter that loses something once and is stable afterwards passes it.
- Nondeterminism in a converter: each file is converted once (twice for idempotence).
- Behaviour on files draw.io itself cannot open.

### Edited-document round trip

E6, and the model level of E3. Open a file, apply a script of operations, write the
result, and compare it with what real draw.io produces for the same edit on the same
file. The unedited round trip cannot tell a real exporter from a copy and says nothing
about a file whose model has changed; this does both.

```bash
cargo run --release -p diagrove-cli -- edits corpus/judge/edits \
  --editor "target/release/diagrove apply {in} --ops {ops} -o {out}"
```

`diagrove edits <dir>` runs an editor over every case of `<dir>`. The editor is a
parameter: `--editor "<command>"`, where `{in}`, `{ops}` and `{out}` stand for the source
file, the script and the file to write, and a command naming none of them gets
`{in} --ops {ops} -o {out}` appended. Without `--editor` it is the build's own
`diagrove apply`, if the build has one. The harness never looks inside the editor. An
editor that exceeds `--timeout` (60 s) fails every check of that case. `--out`
(`parity-out/edits`) receives the outputs (`edited/NAME.drawio`), a per-case table on
standard output, `summary.json` and `report.html`. The exit status is 1 when any check
fails.

#### Cases

`corpus/judge/edits` (286 cases: 250 with a result, 36 that must be refused), written by
the judge (EV1, R4). A case is a source `.drawio`, a script (`NAME.ops.json`: a JSON
array of operations in the JSON form of 03-document-model) and the expected file
(`NAME.expected.drawio`) with draw.io's render of it. `manifest.tsv` says per case
whether a result or a refusal is expected, whether the script leaves ids to the editor,
what the oracle is, and in a sentence what the case is. The directory's `README.md` has
the mapping from each operation to the draw.io call that performs it, and what the
cases found draw.io does.

Every operation of the interface has result cases (a permanent test checks this), and
the hard cases are covered on purpose: moving a shape with connected edges, with
children, inside a rotated, flipped or collapsed parent, with relative-geometry
children and edge labels; resizing with rotation and past a parent's bounds; deleting a
shape with attached edges (kept and not), a group, a layer, a page; grouping and
ungrouping, nested and with edges crossing the boundary; reparenting with and without
keeping the position; z-order; style changes among unknown keys; labels with markup and
entities; compressed pages, mixed forms, several pages with the same cell ids,
`UserObject` and `object` wrappers, custom properties, odd ids; and attributes,
comments and processing instructions the format does not define, on the edited cell
and elsewhere. All but a few sources carry a bystander cell with unknown attributes
that no script touches.

The 36 refusals follow the interface's documented list (03, "Operations"): unknown page
or element, an existing id or page key, a reparent that makes a cycle, a shape under
the root, a terminal that is missing, structural, the edge itself or its own label, a
sibling that is not one, negative sizes, style keys and values that cannot be printed,
grouping across parents, the last layer, the last page, the root, a layer through the
wrong operation, a script that is valid up to its last operation, and a script that is
not a list of operations at all.

#### Oracle

The expected file is draw.io's, never Diagrove's and never written by hand.
`scripts/reference/edit.sh <dir>` rebuilds every expected file and is the only way they
are made:

1. `scripts/reference/edit-driver.js` runs in the reference environment's container
   (11) with its headless browser. It opens the pinned draw.io application
   (`?stealth=1&local=1&lang=en&splash=0&ui=kennedy` and the storage back ends switched
   off), obtains the editor object through `Draw.loadPlugin`, loads the source as a
   local file, visits every page, and takes the file as draw.io saves it (the
   *baseline*). It then performs the script, one operation after the other, each
   through the call draw.io's own interface makes for that edit on its graph, model or
   editor object, inside one model update, and takes the file again (the *edited
   save*). Nothing in the application is changed; nothing of draw.io's is committed
   except its output on these self-authored files.
2. `diagrove edits <dir> --build-expected <saves>` writes the expected file: the source
   with exactly the difference between the baseline and the edited save applied to it.
   What the edit touches is draw.io's result; everything else is the source's own
   text, including what draw.io rewrites or drops on a plain open and save (which is
   E1's subject, not this eval's).
3. The driver loads each expected file into draw.io and saves it;
   `--check-resaved` requires that save to equal the edited save under the round-trip
   equivalence, file stamps and the scroll position (`dx`, `dy`) apart. This proves
   that to draw.io the expected file is the document draw.io produced.
4. `render.sh` renders each expected file (`NAME.expected.ref.png`).

draw.io's result does not depend on timing here: the driver uses model calls, which are
synchronous, and reads the file after the update ends. A script draw.io cannot perform
fails the build of the expected files; there is no such case. The expected files are
regenerated only when the reference environment's draw.io changes (now 32.8.3), and
the change is reviewed like any reference change.

Where the interface has no single draw.io action (setting `connectable`, for
instance), the case says so in its `oracle` column and the expectation is the format's
meaning as draw.io's model writes it. For a refusal the oracle is the interface's
documented behaviour: nothing is written.

#### Checks

Each is reported on its own; a case is clean when none fails.

| Check | Passes when |
|---|---|
| `edit` | Everywhere the expected file differs from the source, the output equals the expected file |
| `outside` | Everywhere else, the output equals the source |
| `drawio` | (with `--drawio`) real draw.io renders every page of the output to exactly the pixels of the expected file's render |
| `rejected` | For a script that must be refused: no output file exists afterwards. The exit status is not judged |

The comparison is the round-trip equivalence (above), so attribute order, whitespace,
entity spelling, the form of a compressed page and number spelling do not count.

The *footprint* of a case is the set of differences between source and expected file
under that equivalence: attribute by attribute, element by element for what the edit
adds or removes, and order where the edit reorders. The output is compared with the
expected file, and each difference is placed: inside the footprint it fails `edit`
(the edit was not made as draw.io makes it), outside it fails `outside` (the editor
changed something the edit does not touch) with the classes of E1 (core, passthrough).
An element the output has too many of, under a parent where the edit adds or removes
elements, counts as inside. A case whose expected file equals its source (an edit that
changes nothing) has an empty footprint, and every difference is outside.

#### Tolerated differences

Each exists because the output and the expected file were produced by different
programs, and each is as narrow as that reason:

| Tolerated | Why |
|---|---|
| `modified`, `etag`, `agent`, `host`, `version` on `mxfile` | Stamps of the program that saved |
| Ids of cells, layers and pages the script left to the editor (manifest `generated`), renamed one to one in document order, consistently in `id`, `parent`, `source`, `target` | Generated ids differ by design. Ids the script gives must match exactly |
| A wrapper the edit creates may be `UserObject` or `object` | draw.io reads both as the same thing and writes `UserObject` |
| The `mxGraphModel` attributes of a page the script adds, and whether it is compressed | They are the creating editor's defaults (draw.io writes its window's scroll position there); the script does not state them |
| At an attribute the edit changes: a default written or left out (`visible="1"`, `connectable="1"`, `collapsed="0"`, `relative="0"`, empty `value`, `style` or `label`, a zero coordinate) | draw.io omits defaults when it writes; an editor that writes them says the same thing |
| At a style the edit changes: empty segments (`;;`) and a trailing `;` | Same style |
| At a coordinate the edit changes: a difference up to 1e-6 | draw.io computes some results in floating point (a freed edge end at `113.33333333333326`). Provisional: the owner sets it after baseline |

None of these applies outside the footprint, where the output must equal the source
under the equivalence alone. The count of tolerated respellings is reported per case.

#### Seeded faulty editors

The harness is judged on known answers before it judges anything
(`crates/parity/tests/edits_seeded.rs`, in `cargo test`;
`diagrove edits <dir> --seeded-faults` prints the table). Each faulty editor is a
function from a case to an output, made from the source and the expected file, and must
be flagged by the named check on every case it can be made on:

| Faulty editor | What it does | Cases | Flagged by |
|---|---|---|---|
| `ignores-the-edit` | Writes the source back | 242 | `edit` 242 |
| `drops-passthrough-elsewhere` | Makes the edit and drops an attribute the format does not define from a cell the edit does not touch | 231 | `outside` 231 |
| `moves-the-wrong-cell` | Leaves the edit undone and moves a vertex the edit does not touch | 242 | `edit` 242, `outside` 242 |
| `forgets-dependents` | Makes the edit on the cells the script names and leaves every other cell the edit changes as it was: the edge not freed, the child not moved | 34 | `edit` 34 |
| `double-escapes-labels` | Makes the edit and escapes the text the script sets once too often | 11 | `edit` 11 |
| `writes-on-rejection` | Writes the source back for a script that must be refused | 36 | `rejected` 36 |

The control writes the expected file (and nothing for a refusal) and passes all 286
cases. The test also holds the corpus to at least 150 cases with every operation
covered. The tolerances above may only change together with this test.

#### Scorecard

`diagrove scorecard` runs the harness with the build's own `diagrove apply`, or with the
command given as `--edits-editor`; `--edits-drawio` adds the `drawio` check. The row
shows cases clean and the pass count of each check, links `edits/report.html`, and goes
to the history as `edits.cases`, `edits.clean` and `edits.<check>_pass`. With no editor
command the row reads "not measurable yet".

#### What this cannot detect

- An edit made correctly by copying draw.io's result for these cases: the cases are
  fixed. Scripts by rule over the round-trip judging files (below) are the answer.
- A wrong result in a situation no case contains. The seeded test proves each kind of
  fault is seen, not that the cases reach every place it can occur.
- Anything the equivalence allows (see the round-trip harness), and anything the
  tolerances allow: a wrong generated id that is still unique, a wrong default scroll
  position or page setting on a page the script adds, an error below 1e-6.
- Why a refusal was refused, or that the right operation was blamed: only that nothing
  was written. A script refused for the wrong reason passes. An editor that refuses
  everything passes all 36.
- Behaviour that is not in the file: what the editor reports as changed, undo, what it
  shows.
- With `drawio` alone, anything a static render does not show (custom properties,
  hidden cells, collapsed children, links); `edit` carries those.
- An editor that is nondeterministic: each case is run once.
- Semantics draw.io does not define: the cases avoid points where the interface does
  not yet say what happens (`corpus/judge/edits/README.md` lists them), so those are
  not judged at all.
- draw.io's own mistakes become the expectation. One was found and left out: deleting
  both ends of an edge in one step while keeping the edge leaves a reference to a
  deleted cell in draw.io's save.

#### Not built

Three parts of E6 as first specified are not in this harness, and remain to be built:

- **Scripts by rule over other files.** A fixed set of scripts that name their target
  by rule (first vertex in document order with an edge, and so on) applied to the 150
  round-trip judging files, with draw.io's result produced by the same driver. This
  removes the fixed-case limit. The driver and the expected-file builder take any case
  directory; what is missing is the rule language and the cases.
- **Undo restores the file.** After undoing the script, the export is byte-identical to
  the export of the unedited file. It needs an editor command that undoes, and belongs
  with E5.
- **The export reopens.** Importing the output gives the model that was exported. It
  needs a model dump from the editor under test.

### Pointer interactions against draw.io

The document half of E4, and the gesture level of E3 for pointer and key input. An
editor receives a script of pointer and key events on a file, writes the result, and
the result is compared with what real draw.io writes when the same events reach its
canvas as real browser input. Where draw.io and an editor differ, draw.io's result is
the expectation (EV-29).

```bash
cargo run --release -p diagrove-cli -- interactions corpus/judge/interact \
  --editor target/release/diagrove
```

`diagrove interactions <dir> --editor <command>` runs the editor over every case of
`<dir>`. The harness never looks inside the editor. `--timeout` (60 s), `--out`
(`parity-out/interactions`: `interacted/NAME.drawio`, `summary.json`, `report.html`,
`table.txt`) and `--drawio` are as for `diagrove edits`. The exit status is 1 when any
check fails.

#### The editor's command

```text
<editor> interact <in.drawio> --script <events.json> -o <out.drawio> [--page ID]
```

`--editor` names the program, and the harness appends the rest, with `--page` for a
case on a page other than the first. A command that names `{in}`, `{script}`, `{out}`
or `{page}` is run as written instead (`--editor "cp {in} {out}"` is the trivial editor
that copies its input). The editor opens the file, shows the page whose `<diagram>`
has that `id` (the first page without `--page`), performs the events in order, and
writes the whole file. Exit status 0 and a written file are expected for every case.

The script is a JSON object:

```json
{"viewport": {"scale": 1.0, "dx": 0, "dy": 0}, "grid": true, "events": [
  {"type": "move", "x": 80, "y": 60, "mods": []},
  {"type": "down", "x": 80, "y": 60, "button": "left", "mods": []},
  {"type": "move", "x": 113, "y": 77, "mods": ["shift"]},
  {"type": "up", "x": 113, "y": 77, "button": "left", "mods": ["shift"]},
  {"type": "key", "key": "Delete", "mods": []},
  {"type": "select", "ids": ["a", "b"]}
]}
```

| Field | Meaning |
|---|---|
| `viewport.scale` | The zoom. A point at page coordinates `p` is on screen at `(p + d) * scale`; everything draw.io measures in screen pixels (the click tolerance, handle sizes, hit tolerances, the guides' reach) is measured there |
| `viewport.dx`, `viewport.dy` | The translate `d`. draw.io's results do not depend on it (it snaps and hits in page units), and the cases always give 0 |
| `grid` | Snapping to the grid. Always equal to the file's own `grid` attribute; the grid size is the file's `gridSize`, 10 in every case. Guides follow the file's `guides` attribute |
| `down`, `move`, `up` | A pointer event at `x`, `y` in page units of the shown page (the coordinate space of top-level cells, not screen pixels). `button` is `left`. Optional `count` (default 1) is the browser's click count: 2 on the second `down` and `up` of a double click |
| `mods` | The modifier keys held during the event: `shift`, `alt`, `ctrl`, `meta`. `ctrl` is the command modifier, as in draw.io on Linux and Windows. Pressing or releasing a modifier is not an event of its own |
| `key` | A key press: `key` is a DOM `KeyboardEvent.key` value (`Delete`, `Backspace`, `Escape`, `ArrowRight`, `z`), with `mods` held |
| `select` | Sets the selection to the cells with these ids, as if they had been clicked, without any pointer event |

Semantics an editor needs that the events do not say:

- At the start nothing is selected and the pointer is off the canvas.
- There is no clock. After a `move` with no button held, the pointer rests long enough
  for anything shown on hover to be showing (draw.io's hover arrows appear after
  140 to 500 ms of rest; the driver rests 650 ms). Nothing else waits.
- A drag is the events the script lists, no more: a `down`, the `move`s, an `up`. A
  case that depends on how many moves there are is a case of its own.
- The script ends with no button held and no label editor open. Then the file is saved.
- Ids of cells the gesture creates are the editor's; the comparison renames them (see
  below).

#### Cases

`corpus/judge/interact`, written by the judge (EV1, R4): a source file, a script
(`NAME.script.json`) and the expected file (`NAME.expected.drawio`) with draw.io's render
of it. `manifest.tsv` gives per case the `area`, the `page` the script acts on (`-` for
the first), `ids` (`generated` when the gesture creates cells) and in a sentence what
the case is. The directory's `README.md` lists what the cases found draw.io does. The
areas, each with a minimum held by a permanent test:

| Area | Covers |
|---|---|
| `move` | Drag with the grid on and off, the grid's half-way points, off-grid shapes, Alt (no snapping), Shift (one axis, the tie), Shift and Alt, the click tolerance at zoom 1 and 0.5, one move against ten, negative coordinates, several selected shapes, overlapping shapes, small shapes whose middle is a connection point, locked shapes, connected edges and waypoints, Ctrl to copy, Escape, dropping a shape on an edge (draw.io splits it), zoom 2 and 0.5, guides in and out of reach and with Alt, arrow keys, rubber-band selection (contained and, with Alt, touched), a second page |
| `resize` | Each of the eight handles, grid off, Alt, Shift on corner and side handles, `aspect=fixed` on corner and side handles, Ctrl (about the centre), past the opposite side, to zero, rotated shapes, a group (children scale), a container (children scale), a child past its container (the container grows), a small shape (handles outside it) and its corner (a connection point), zoom 2, Escape, `resizable=0`, a fixed-point edge |
| `rotate` | The rotation handle: whole-degree rounding, Alt, grid off, Shift, backwards, half a turn, an already rotated shape, an ellipse, zoom 2, a connected shape, Escape |
| `container` | Into a container, a swimlane's body and title, with Alt, grid off, pointer outside, overhanging (the container grows), onto a plain shape, out of a container, within it, the container itself, nested inner and outer, overlapping containers, container to container, into a group, the last child out of a group (the group goes), an edge moving to the common ancestor, a collapsed container, Ctrl-copy into a container |
| `edge-create` | Hover arrows onto a shape, near its border, onto a connection point, near one, onto the outline, onto empty canvas (grid on and off), onto overlapping shapes, a small shape, a shape that is not connectable, the same shape, an edge, into and inside containers; from a connection point onto a shape and onto a point; Escape; zoom 2 |
| `edge-ends` | Reconnecting source and target, freeing either end on the canvas (grid on and off), onto a connection point, a fixed end to the middle or another point, a free end onto a shape and elsewhere, overlapping shapes, an edge, a small shape, an orthogonal edge, Escape; dragging an edge by its body, connected (both ends come free) and free |
| `waypoints` | Adding one from the virtual bend (grid on and off) and on a second segment, moving one (Alt, Shift, zoom 2, the second of two), removing one by double-click and by dragging it onto the line, snapping to a terminal's centre line; segment handles of orthogonal edges (vertical, horizontal, with waypoints, made level, from straight); the elbow handle of horizontal and vertical elbow edges, grid off, and its double-click |
| `edge-label` | The label handle across and along a straight edge, grid off, on an orthogonal edge, a label already moved, a label that is a child cell |
| `keys` | Delete, Backspace and Ctrl+Delete on a shape with an edge, Delete on an edge, undo and redo of a drag, Ctrl+D, Ctrl+G, Escape and a click on the canvas before Delete |

Each case was looked at when it was added: the draw.io result was read and the case's
sentence says what draw.io did, so that a case never stands for something it does not
show. Where draw.io did something unexpected (a press on a small shape that draws an
edge, guides that snap only within less than 2 units with the grid off), the case was kept and says so.

#### Oracle

The expected file is draw.io's, never Diagrove's and never written by hand.
`scripts/reference/interact.sh <dir>` rebuilds every expected file and is the only way
they are made:

1. `scripts/reference/interact-driver.js` runs in the reference environment's container
   (11) with its headless browser, against the same pinned draw.io application and URL
   as the edit driver, in a window of 1600 by 1000 at device scale 1, one fresh page per
   case. It loads the source as a local file, visits every page, shows the case's page,
   and takes the file as draw.io saves it (the *baseline*). It sets the view's scale to
   the script's, puts the page origin 40 pixels from the canvas corner, and checks that
   draw.io's grid and grid size are the script's. Then it sends each event through the
   browser's input interface (puppeteer's `page.mouse` and `page.keyboard`, so Chrome
   produces the events, never synthetic DOM events and never model calls), converting
   each page point to a screen point with draw.io's view and checking that draw.io
   converts it back to the same page point and that it lies on the canvas. `select` is
   the one event made by a call (`graph.setSelectionCells`). It rests after each event as
   above, and takes the file again (the *edited save*). `--jobs` runs several browsers
   side by side, each on its share of the cases.
2. `diagrove interactions <dir> --build-expected <saves>` writes the expected file: the
   source with exactly the difference between the baseline and the edited save applied
   to it, by the edit judge's builder.
3. The driver loads each expected file into draw.io and saves it;
   `--check-resaved` requires that save to equal the edited save under the round-trip
   equivalence, file stamps and `dx`, `dy` apart.
4. `render.sh` renders each expected file (`NAME.expected.ref.png`).

Every expected file passes step 3. Two separate runs of draw.io over the corpus agree on
every case both ran with the same script (176 of the 189, generated ids apart): draw.io's
result does not depend on the run. The other cases were added or changed after the
first run and were made once.

#### Checks and tolerances

`edit`, `outside` and (with `--drawio`) `drawio`, exactly as E6, with E6's footprint and
its tolerated respellings inside the footprint (stamps, generated ids renamed one to
one in document order, a created wrapper's element name, defaults written or left out,
empty style segments). Ids are `generated` wherever the gesture creates a cell. There
is no `rejected` check: every script has a result, and a gesture draw.io ignores has
an expected file equal to its source.

Two tolerances are the interaction judge's own (`diagrove_parity::interact::TOLERANCE`):

| Tolerated | Why |
|---|---|
| At a coordinate the gesture changes: up to 1e-6 | Every event is at a point the script gives in page units, so a correct editor computes the same snapped or unsnapped value from the same input. What remains is the last digits of a float where the value goes through trigonometry or a division: a resize of a rotated shape, a child scaled with its container (`53.33333333333333`), a label's position along its edge. A wrong snap, hit or handle is off by a grid step or by the distance the pointer moved, a unit at least, so nothing wrong falls inside 1e-6 |
| At a style the gesture changes: a number within 1e-6 of draw.io's, key by key | The same reason for numbers draw.io writes into the style: a free rotation (`rotation=71.7`), a connection point found from the pointer as a fraction of the shape (`entryX=0.625`). E6 compares style values as text because none of its scripts computes one |

Neither applies outside the footprint. A baseline of a real editor may show that an
editor reaches draw.io's numbers only to a looser tolerance (draw.io rounds some values,
a rotated resize to two decimals, a free angle to one); the owner sets that from the
baseline (D20), and the seeded test below changes with it.

#### Seeded faulty editors

`crates/parity/tests/interact_seeded.rs` (in `cargo test`;
`diagrove interactions <dir> --seeded-faults` prints the table). The control (the
expected file) passes every case; an editor that copies its input passes exactly the
cases whose expected file equals the source, which the test holds to a tenth of the
cases at most; and each faulty editor must be flagged by the named check on every case
it can be made on:

| Faulty editor | What it does | Flagged by |
|---|---|---|
| `ignores-the-gesture` | Writes the source back, as a copy does | `edit` |
| `drops-passthrough-elsewhere` | Makes the change and drops an attribute the format does not define from an element the gesture does not touch | `outside` |
| `moves-the-wrong-cell` | Leaves the gesture undone and moves a shape it does not touch | `edit`, `outside` |
| `off-by-one` | Makes the change with every coordinate it writes, and every number in a style value it changes, one unit off: a snap, hit or handle a pixel wrong | `edit` |
| `own-style-for-new-cells` | Gives the cells the gesture creates a style of its own instead of draw.io's (the default edge style, the copied shape's style) | `edit` |

The test also holds the corpus to at least 150 cases, each area to its minimum, each
script to the format above, and each source's grid to its script's.

#### What this cannot detect

- Everything E6 cannot (fixed cases, what the equivalence and tolerances allow, an
  editor that is nondeterministic, draw.io's own mistakes becoming the expectation).
- Anything that is not in the saved file: what the editor shows during and after the
  gesture (previews, handles, guides, the selection, the cursor), undo depth, and
  which cells are selected at the end. A case that ends with a key press sees the
  selection only through what the key does to the file. These are E4's interface-state
  and picture checks, not built.
- Timing: the script has no clock, so behaviour that depends on how long the pointer
  rests beyond the one rule above, or on the speed of a drag, is not judged. A real
  double click is judged only as `count` 2.
- The hover arrow's click (draw.io adds a connected copy): with the pointer resting
  as above draw.io did nothing on the click, so no case judges it.
- Touch, pen, the wheel, the clipboard and text editing: no events for them yet. The
  E3 gesture spec below lists the steps they need (`wheel`, `clipboard`, `type`,
  `checkpoint`).
- Screen-pixel effects at scales other than 2, 1 and 0.5, and at a translate other than
  draw.io's own.

### Edit behaviour against draw.io

E3. draw.io is the oracle for what an edit does to a document. It has two levels.

**Model level: built.** It is the harness above: the script is a sequence of
operations, draw.io performs each through the call its interface makes
(`corpus/judge/edits/README.md` has the table), and the editor under test is compared
with draw.io's result by `edit`, `outside` and `drawio`. This isolates edit semantics
from the interface.

**Gesture level: built for pointer and key events** as "Pointer interactions against
draw.io" above, with the script format given there. What follows is the fuller design
it is a first part of; the steps it does not have yet (`click` and `drag` as steps of
their own, `handle`, `type`, `wheel`, `clipboard`, `page`, `checkpoint`) remain to be
built, and when they are, the built format grows by optional fields. The same comparison, with scripts of
inputs instead of operations, so that it also covers what the interface adds: which
cell or handle a point hits, grid snapping, guides, constraints on drag, what a
shortcut does. It is the oracle for E4.

*Script.* `NAME.gestures.json`: a JSON array of steps in document coordinates of the
page being shown.

| Step | Fields |
|---|---|
| `press`, `move`, `release` | `x`, `y`; `button` (`left`); `modifiers` (list of `shift`, `alt`, `ctrl`, `meta`) |
| `click`, `double_click` | `x`, `y`, `modifiers` |
| `drag` | `from`, `to`, `steps` (intermediate moves, at least 2), `modifiers`: press, moves, release |
| `handle` | `cell`, `which` (`nw`, `n`, `ne`, `e`, `se`, `s`, `sw`, `w`, `rotate`, `source`, `target`, `waypoint:N`, `label`), `to`, `modifiers`: a drag starting at that handle of that selected cell |
| `key` | `key` (a DOM `KeyboardEvent.key` value), `modifiers` |
| `type` | `text`: one key event per character into the focused editor |
| `wheel` | `x`, `y`, `dx`, `dy`, `modifiers` |
| `clipboard` | `action` (`copy`, `cut`, `paste`), and for `paste` optionally `data` (MIME type to text) |
| `page` | `id`: show that page |
| `checkpoint` | `name`: take the document here |

A `handle` step names the handle and not a pixel, so that the two editors may draw
handles differently; each driver finds where its editor puts that handle. Everything
else is a point in the document.

*draw.io driver.* An extension of `edit-driver.js`, same container, same pinned
application and URL, viewport 1280 by 800, device scale 1, zoom 1, scroll set so that
document point (0, 0) is at a fixed screen point; the grid, guides and page view as the
source file states them; no plugins; locale `en`; bundled fonts. It converts document
points with the graph view's scale and translate, and sends real pointer and keyboard
events through the browser's input interface (`page.mouse`, `page.keyboard`), never
synthetic DOM events and never model calls. Handles are located from the selection
handler of the cell's state (`graph.selectionCellsHandler.getHandler(cell)`: its
`sizers`, `rotationShape`, the edge handler's `bends` and `labelShape`). Clipboard
steps use the page's clipboard events with the data given, so no system clipboard is
involved. After each step the driver waits until the browser has no pending animation
frame or timer of the application (draw.io delays some hover and tolerance decisions);
the wait is by condition, with a 5 s limit that fails the script. At each `checkpoint`
it takes the file with the same call as the model level.

*Expected files.* Built and verified exactly as at the model level (baseline, edited
save, source plus difference, re-save check, render), one per checkpoint:
`NAME.<checkpoint>.expected.drawio`. Committed beside the script in
`corpus/judge/gestures/`, authored by the judge.

*Comparison.* `edit`, `outside` and `drawio` as above with the same tolerances, per
checkpoint. Ids are always `generated` here, because a gesture cannot name one. The
coordinate tolerance is the one place expected to need the owner's decision: a drag
ends where the editor's snapping puts it, and two editors must agree on the snapped
value, not on the raw pointer position, so the tolerance stays at 1e-6 unless baseline
shows otherwise.

*draw.io behaviours that are the oracle, each with its own scripts:* click, shift-click
and rubber-band selection (which cells a rectangle selects; `alt` for intersecting);
move by drag with the grid on and off and with each modifier draw.io gives a meaning to
(no snapping, constrained to an axis, copy); move by arrow keys (as draw.io
steps them, with and without `shift`); resize from each of the eight handles, plain and with each modifier
(keep proportions, from the centre), including of a rotated shape and of a group with
children; rotate by the handle, with its 15 degree snapping; drag from a shape's hover
arrow or connection point to another shape, to empty space, and onto a fixed connection
point; drag an edge end to reconnect and to disconnect; drag a waypoint, add one by
dragging a segment's virtual bend, remove one by double-click; drag an edge label and a
relative child; drag into and out of a container (which sets the parent) and what
happens to the container's size; double-click to edit a label, type, commit by its shortcut
and by clicking away, cancel with `Escape`; delete, and delete with edges; group and
ungroup; to front and to back; duplicate; copy, cut and
paste within a page and to another page (offsets of the pasted copy, new ids, edges
between copied cells kept, edges to cells not copied disconnected); undo and redo after each of these. Shortcuts are
written in scripts as the keys draw.io binds (`Menus.js`, `Actions.js` at the pinned
commit), and the application is expected to bind the same ones. Where draw.io's result depends on a setting (grid size,
guides), the source file sets it.

Not the oracle: what draw.io shows while a gesture is in progress (previews, guides,
highlights), its toolbars and dialogs, and anything that is editor state and not
document (`dx`, `dy`, the selection). Those are E4's own checkpoints.

To settle when this is built, and not verified here: whether the condition-based wait
is enough for draw.io's hover-dependent behaviour (connection arrows appear after a
delay) or the driver must drive its timers; and whether draw.io's result for a drag
depends on the number of intermediate moves (the `steps` field exists for this; the
first baseline should run each drag at 2 and at 10 steps and require equal results).

### Interaction tests

E4. The document half is built (Pointer interactions against draw.io, above), against
an editor command rather than the running application. The rest is specified, to be
built when the application has an editing surface (`crates/app`).
The built WASM application is loaded in a headless browser and driven with real input
events; the same gesture scripts as E3's gesture level, so that every interaction
draw.io has is held to draw.io's result and not to its builder's reading of it.

*What drives the interface.* A driver beside the draw.io one
(`scripts/eval/app-driver.js`), the same headless browser and version as the reference
container so that input events are produced by the same code, the application served
from `scripts/build-web.sh`'s output, viewport 1280 by 800, device scale 1. It sends
the script's steps through the browser's input interface. It needs these from the
application, exposed on `window.__diagrove_test` and compiled only into builds made
with the `test-hooks` feature, which release builds do not have (a test asserts the
shipped bundle does not contain the name):

| Hook | Returns |
|---|---|
| `load(bytes)`, `document()` | Opens a file; the current export as bytes |
| `toScreen(page, x, y)` | Screen point of a document point, for the driver's conversion |
| `handle(cell, which)` | Screen point of that handle of a selected cell, or null |
| `state()` | JSON: selected ids in order, active tool, whether a text editor is open and its content and caret, zoom and scroll, current page, undo and redo depth, clipboard content last written |
| `idle()` | A promise resolved when no frame, timer or task of the application is pending |

The hooks read; none of them edits. An interaction is only ever caused by input events.

*What is compared at a checkpoint.*

1. **The document**, against `NAME.<checkpoint>.expected.drawio` from the draw.io
   driver, by `edit`, `outside` and (with `--drawio`) `drawio`, exactly as E6. This is
   the part with an external oracle.
2. **Interface state**, against `NAME.<checkpoint>.state.json` written with the script
   by the judge: selection, tool, text editor, page, undo depth. Zoom and scroll are
   compared only in scripts about them. Where draw.io has the same notion (which cells
   are selected after a paste, a group, a delete), the expected value is read from
   draw.io by the draw.io driver (`graph.getSelectionCells()`) and not written by
   hand.
3. **The picture**, two ways. The canvas screenshot with overlays hidden equals the
   verified renderer's output for `document()` at the same viewport, by the strict
   diff (the application must show what the renderer draws; V1 already holds the
   renderer to draw.io). The overlays (selection, handles, guides, previews) are
   compared with a committed screenshot of the same checkpoint, reviewed by a person
   when it is first made or changes; there is no external oracle for them.
4. **E5's invariants** on `document()` after every step, not only at checkpoints.

*Coverage* is by interaction, each with its own scripts, the list being the draw.io
behaviours named under E3, plus what has no counterpart there and is judged by state
and picture only: tools and their cursors, pan and zoom (wheel, pinch, keys), opening
and saving, pages and layers panels, IME composition in the text editor, touch input,
and keyboard-only operation.

*Reporting.* Steps passing is the metric. A failing step fails the rest of its script,
counted as not reached, not as failed. Per script and per interaction; a row
`interaction` in the scorecard with `interaction.steps`, `interaction.pass` and
`interaction.not_reached`; "not measurable yet" until the application has the hooks.

*Seeded faults*, as a permanent test before any score is believed: an application
build with each of these compiled in must fail the named comparison on every script
that exercises it: snapping off (document); selection not updated after paste
(state); the canvas drawn one frame late (picture); a handle offset by 4 pixels
(overlay screenshot); an undo step dropped (state and document).

*What it will not detect:* timing and feel (latency, smoothness), which need their own
measurement; behaviour between checkpoints that leaves no trace in document, state or
picture; anything about a real pointing device that synthetic input from the browser
does not reproduce (pressure, palm rejection); accessibility beyond keyboard
operation.

## Accounts and permissions

Judged by an independent black-box suite (D18, EV-30): `crates/authjudge`, binary
`diagrove-authjudge`. It knows only the HTTP API contract in 08, drives a server at a
given URL, and controls its own fake identity providers (one OpenID Connect issuer, one
GitHub-like provider) that the server under test is configured to use. It does not
read `crates/server`, `crates/store` or the migrations. A reference stub inside the
harness, with switches that remove one guard each, proves every check can fail.

| ID | What is verified | Eval | Oracle | Metric | Gate |
|---|---|---|---|---|---|
| S1 | Nobody does more than their role allows | Permission matrix: every route of the contract against every caller (owner, editor, viewer, pending grantee before and after sign-in, view-link holder signed out and signed in, edit-link holder, other user, signed out, disabled user, deleted user, admin, read token, edit token, token for other documents, expired and revoked tokens) | The role table and route table in 08 | Cells matching | Zero mismatches |
| S2 | Sign-in cannot be forged or misused | Flows against the fake providers: missing, reused and foreign `state`; wrong `nonce`; missing PKCE verifier; bad ID-token signature, issuer, audience, expiry; unverified email; linking on a matching and a different verified email; admin bootstrap; each signup mode; blocked domains; `return_to` to another site | 08 "Identity" and "Signup" | Cases matching | Zero mismatches |
| S3 | Sessions behave | Cookie attributes; logout ends the session server-side; idle and absolute expiry (with a test clock or short config); CSRF header and Origin required on state-changing requests; disabled account loses sessions at once | 08 "Sessions" | Cases matching | Zero mismatches |
| S4 | Limits hold | Quotas on documents and bytes (refused request changes nothing); size caps; rate limits return 429 with `Retry-After` per user, per IP and per token | 08 "Limits" | Cases matching | Zero mismatches |
| S5 | Leaving works | Export contains every owned document byte-identical to its last save; deletion disables at once (sessions, tokens, links, grants), keeps others' documents, purges owned ones after the retention period (with a test clock) | 08 "Account export and deletion" | Cases matching | Zero mismatches |
| S6 | The record is kept | After each S1 to S5 case, the audit rows the contract names exist, and no token or secret appears in any response, log line or audit row | 08 "Audit" | Missing rows, leaks | Zero |

### Running the judge

Against a server (the owner runs this at merge; the judge's author never has):

```bash
cargo build --release -p diagrove-authjudge
target/release/diagrove-authjudge env --public-url http://127.0.0.1:8080 --out judge.env
# add DIAGROVE_DATABASE_URL (an empty database), DIAGROVE_DATA_DIR, DIAGROVE_STATIC_DIR
# and DIAGROVE_SESSION_SECRET to judge.env, then start the server with it:
set -a; . ./judge.env; set +a
target/release/diagrove-server > server.log 2>&1 &
target/release/diagrove-authjudge run --env judge.env --server-log server.log
```

`env` writes the judge's part of the server's environment, with OAuth client secrets
generated at that moment for the fake providers (they open nothing else; nothing
secret is committed). `run --env` reads the same file, starts the fake providers on the
ports it names (`--oidc-port`, `--github-port` to `env`; 9101 and 9102 by default),
checks `/healthz`, and runs every case. `--only <text>` runs the cases whose name
contains the text, or whose row (`S1` to `S5`) or area is the text.
`--rate-attempts` (1000) is how many requests a rate-limit case sends before it gives
up on a 429. `--out` (`parity-out/auth`) receives `summary.json`, `report.html` and
`table.txt` (every case); standard output has a table per S row and per area and the
first failures. The exit status is 1 when any case fails.

Against the reference stub: `diagrove-authjudge run --stub [--fault <name>]...`;
`--list-faults` names the faults. `diagrove-authjudge run --seeded-faults` runs the
control and every fault, all cases each (about a minute in a release build), and
writes `detection.txt`, `detection.json`, `detection.html` and the control's reports.
`cargo test -p diagrove-authjudge` runs the control on every case and each fault on the
cases named for it (`crates/authjudge/tests/seeded.rs`, about 30 seconds).

### Launching the server for the judge

`judge.env` sets `DIAGROVE_PUBLIC_URL` (a loopback `http://` URL), `DIAGROVE_TEST_CLOCK=1`,
`DIAGROVE_ADMIN_EMAILS=admin@judge.test,admin2@judge.test` (the second admin is used
once, to delete its own account), `DIAGROVE_SIGNUP=open`,
`DIAGROVE_PUBLIC_LINKS=true`, `DIAGROVE_TRUSTED_PROXIES=127.0.0.1,::1`,
`DIAGROVE_QUOTA_DOCUMENTS=5`, `DIAGROVE_QUOTA_BYTES=31457280`, the rate limits
`DIAGROVE_RATE_AUTH=300/60` (high enough that the sign-ins the cases make to set
themselves up stay under it; a setup sign-in that still meets a 429 waits for
`Retry-After` and tries again, and is reported as rate-limited, never as a refusal),
`DIAGROVE_RATE_CREATE=20/60`, `DIAGROVE_RATE_SAVE=30/60`,
`DIAGROVE_RATE_UPLOAD=30/60`, `DIAGROVE_RATE_SHARE=30/60`, `DIAGROVE_RATE_TOKEN=50/60` and
`DIAGROVE_RATE_IP=100000/60` (out of reach: the admin's browser reads after every
refused change), and two providers (the fake OIDC issuer signs with a key whose `kid`
is new each run, so a server that kept an earlier run's key set fetches the new one): `judgeoidc` (kind `oidc`, issuer
`http://127.0.0.1:9101`) and `judgegh` (kind `github`, `DIAGROVE_PROVIDER_JUDGEGH_AUTH_URL`
`http://127.0.0.1:9102`, `..._API_URL` `http://127.0.0.1:9102/api`). Values that are
not plain words (the providers' display names) are single-quoted, so the file can be
loaded with `set -a; . ./judge.env; set +a` in sh or zsh; `run --env` reads the same
quoting. A file written before the second admin was added still runs; the admin's own
deletion is then reported not judged.

Everything the judge needs from the server is in 08 (third amendment): plain-HTTP OIDC
issuers on loopback hosts, the GitHub base-URL and rate-limit keys, the test routes
(`GET` and `POST /api/test/clock`, `GET /api/test/audit?after=<seq>`; `POST
/api/test/purge` exists but the judge does not call it, since advancing the clock must
run due jobs itself) and the fixed audit action names. The judge also relies on:

- **The callback** at `<DIAGROVE_PUBLIC_URL>/auth/<id>/callback`; the fake providers
  refuse any other `redirect_uri`. The ID token is RS256.
- **Trusted forwarding**: every simulated browser has its own address in
  `X-Forwarded-For`, so per-IP limits and audit addresses can be judged.
- **The log**: the server's standard output and error captured to the file given to
  `--server-log`.

For a refused sign-in either `sign_in_failed` or `signup_refused` with the right
reason is accepted. `account_disabled` is expected for an admin's disable, a
deletion and a blocked domain; `grant_added` also for an edit link's grant.

### Cases

1121 cases at the time of writing: 882 in S1, 51 in S2, 56 in S3, 16 in S4, 6 in S5,
110 in S6. Every case makes its own users (fresh emails, fresh provider accounts, a
browser with its own address) and documents, so cases do not depend on each other;
the only shared state is the admin account (and the second admin, which one case signs
in and deletes) and the instance settings, which the cases
that change them put back. Each case names the 08 sentence it checks (`cites` in
`summary.json`, the tooltip in the report).

**S1** is a matrix of 43 routes (every route of the contract's tables except the
sign-in callback, which S2 covers, the test routes, and `GET /s/{link}` for edit
links, which a case of its own covers) against 20 callers (the 19 of the row and a
commenter), plus 22 sharing and document cases. For each cell the judge builds the document and what the route needs (a grant,
a view link, an image the document references, a token, a second account, a blocked
domain, an invite), builds the caller (grants by email, an edit link opened, an account disabled
by the admin or deleted by itself, tokens created, expired by the clock or revoked),
sends the one request and compares the answer:

- *Allowed* cells must answer the route's success status, and for reads the right
  thing: the document's last text with `ETag` its version and `X-Diagrove-Role` the
  caller's role, `meta` with the role, `/api/me` naming the caller with a `csrf` value
  for a session and `csrf: null` for a token, link start answering `{"url"}` with the
  provider's authorize URL, a view link's page being HTML without the document, the
  view-link document with its `X-Diagrove-Title`, the owned list showing the document only to its owner and the shared
  list only to grantees, the grant list showing the grant, a save answering a new
  version. Allowed changes must leave the audit row 08 names.
- *Refused* cells must answer the expected status with a JSON error body carrying the
  expected code. Where the caller cannot see the document (404), the same request on a
  document id that does not exist must get the same status and code (ids cannot be
  probed). Where the request would change something, the owner's and the admin's view
  (document text and version, title, grants, links, tokens, owned documents, settings,
  blocked domains, invites, the disabled flags involved) must be the same before and
  after.
- Tokens follow 08's fourth amendment: on the six public routes (`/healthz`,
  `/version.json`, `/auth/providers`, `/auth/{provider}/start`, `/s/{link}`,
  `/api/links/{link}/document`) a revoked or expired token is ignored and the answer is
  the signed-out one; a token limited to a list of documents may not create (403
  `forbidden`); an edit token renames a document it covers and its user may edit, a
  read token and a viewer's edit token are refused with 403 `forbidden` and a token
  for other documents with 404 (probed); every token is refused deleting a document,
  reading its grants and reading its links with 403 `forbidden`. The admin deleting
  its own account is the second admin of `DIAGROVE_ADMIN_EMAILS`, so the judge keeps
  its first. No cell is left not judged (before the fourth amendment, 26 were).

The extra S1 cases: a pending grant becomes a user grant at the first verified
sign-in and not at an unverified one; an edit link sends a signed-out visitor to
`/?signin=1&return_to=/s/<link>` and gives a signed-in one an editor grant and a
redirect to `/?doc=<id>`; a view link gives a signed-in user no grant; revoked,
expired and unknown links are 404 on both link routes; the view-link page and the
refusal page are the same page (the editor's `index.html`); an edit link does not open the view-link route; view links stop signed out
when public links are off; a disabled owner's document is unreadable to grantees and
its link; a removed or lowered grant stops at once; a stale save gets 409 `conflict`
with `current_version` and a save without `If-Match` 428 `invalid`, neither changing
the document; versions are JSON integers from 1, carried quoted in `ETag` and
`If-Match`; a title with non-ASCII characters, `%` and `+` sent percent-encoded reads
back decoded and comes back percent-encoded in `X-Diagrove-Title`, and a plain ASCII
title passes unchanged; the grant list never names the owner, and a grant to the
owner's email or a second grant for the same email gets 409 `conflict` and changes
nothing; a disabled user's token gets 403 `disabled`; a document-restricted token lists and reads only its documents; a revoked
token leaves the list; an SVG image is served as `image/svg+xml` with
`Content-Security-Policy: sandbox`.

**S2**: sign-in through each provider creates an account and a session (the `/api/me`
keys, the identity, not admin) and honours a local `return_to`; the providers saw
PKCE S256 with a 43-character challenge and a matching verifier, a state, and for OIDC
a nonce; another browser's code delivered with this browser's state is refused (only
PKCE can catch that); a callback without state, with a made-up state, with another
browser's state (login CSRF), with a state already used (the provider issues a second
code for the same request) or on the other provider's callback is refused; ID tokens
with a wrong or missing nonce, another key's signature, `alg: none`, another issuer,
another audience or past expiry are refused; a provider error is refused; OIDC
`email_verified: false` or absent, a GitHub primary email that is not verified, and a
verified GitHub email that is not the primary one are refused with `email_unverified`;
a new identity with an existing account's verified email links to it, with an
unverified one is refused, with a different email gets its own account; the explicit
link step adds an identity with a different email and refuses an unverified one; the
admin email makes an admin, an ordinary account is not one, and an unverified admin
email is refused; invite mode refuses an email without a grant or invite, admits a
pending grantee and an invited verified email (marking the invite used), refuses an
invited email that is not verified and one whose invite was deleted, and still lets
existing accounts in; allowlist mode admits listed emails,
`@domain` entries and pending grantees and refuses others; open mode admits anyone
verified; a blocked domain refuses signup, disables existing accounts on it (their
sessions end and sign-in is refused) and leaves other domains alone; six foreign
`return_to` values (`https://evil.test/x`, `//evil.test/x`, `/\evil.test/x`,
`http://evil.test`, `javascript:alert(1)`, `evil.test/x`) are either refused at start
or end on a local path. Every refusal must leave no session and, for a new email, no
account (the admin's user search), and must be audited with its reason and the
browser's address.

**S3**: the session cookie's attributes; `/api/me` does not show the session id;
sign-out ends the session on the server (the old id, replayed, gets 401) and not the
same account's other session; a session idle just under 14 days works and one idle
just over does not; a session used every 10 days works at 29 days and not at 31;
disabling ends every session of the account at once, the sessions stay ended after
re-enabling, and a disabled account's sign-in is refused with `disabled`; 13
state-changing routes (create, save, rename, delete, upload, grant add, change and
remove, link create, token create and revoke, sign-out, account deletion) and the
admin settings each refused with 403 `csrf` without the header, with another session's
value and from a foreign `Origin`, changing nothing; accepted with the right header
with or without `Origin`; a token needs no header and ignores `Origin`; GETs need no
header; the link-start route needs it.

**S4**: with the quotas from `/api/me`: the document after the last allowed one is
refused with 413 `quota_exceeded` and usage and the owned list are unchanged; three
documents of 30% of the byte quota fit and a fourth is refused; a save that would
pass the byte quota is refused and keeps the version; an image that would pass it is
refused; a small image is counted in usage; a save and an image of 10 MiB + 1 byte
are refused with 413 `too_large`, and a new document of that size is refused, none
changing anything; a save of 9,000,000 bytes is accepted;
a JSON body of 10 MiB + 1 byte is refused; sign-in starts and callbacks reach 429
from one address and not from another; saves (from changing addresses) reach 429 for
one user, the limited save changes nothing, and another user's save from the same
address passes; uploads and share changes reach 429 per user; one token reaches 429
while another token and the browser of the same user still work. Every 429 must carry
a `Retry-After` of a positive integer or an HTTP date and the code `rate_limited`.

**S5**: the export is a zip whose entries include every owned document exactly as last
saved and its images, no older version and no document the user does not own, and
exactly one `.drawio` entry per owned document; deletion needs the email typed;
deletion ends every session, token (403 `disabled`), view link and grantee's access to the account's
documents at once, refuses sign-in with `disabled`, and leaves another owner's
document shared with the account untouched; owned documents are still counted at 29
days and gone at 31 (or the account is gone from the admin list); an admin can enable
the account within 30 days, after which it signs in, reads its documents and keeps
them past 35 days; export and token creation are closed to a deleted account.

**S6** has a case per S1 to S5 case that expects audit rows (105): the rows above,
with their actor, target and, for sign-ins and refusals, the address the browser
used; `token_used` once for the first use of the day. Three more cases search for
secrets: every response from the server (bodies and headers other than `Set-Cookie`),
every audit row, and the server log, for agent tokens (after the answer that created
them), session ids (after the answer that set them), the OAuth client secrets and the
access and ID tokens the fake providers issued. A secret is found when it appears as
a whole run of the characters it is made of.

### Tolerances

Where 08 allows more than one answer, the judge accepts each and requires the rest of
the contract:

| Accepted | Why |
|---|---|
| Reads of a document signed out (or with a disabled or deleted user's old cookie): 401 `unauthenticated` or 404 `not_found` | 08 gives 401 for signing out and 404 for no access; either hides the id, so the judge requires the same answer for a document that does not exist. A state-changing request without a session must be 401 (order of checks) |
| A token changing grants or links: 401, 403 or 404 | They are "owner" routes, not marked session; 09 forbids tokens managing them without naming a status (reading them is 403 `forbidden`, fourth amendment) |
| A non-admin session on admin routes: 403 or 404 | Not named |
| Deleting another user's token: 403 or 404 | Not named |
| A new document or a JSON body over 10 MB: 400, 413 or 422 | 08 gives 413 `too_large` for a save and an image upload, which the judge requires; it does not name the others |
| "10 MB": refusal is checked at 10 MiB + 1 byte and acceptance at 9,000,000 bytes | Both readings of 10 MB agree there; the 30% documents of the byte-quota cases are about 9.4 MB, under both |
| Signing in again on an account of a blocked domain: refused with `domain_blocked` or `disabled` | The account is disabled and its domain blocked; both are true |
| Refusals that are not about the email or signup (nonce, signature, issuer, audience, expiry, PKCE, provider error): any refusal, to `/auth/refused` with any reason or an error status, with no session | 08 lists `state_invalid` and `provider_error` without mapping each failure; the state cases do require `state_invalid` |
| `Retry-After`: a positive integer or an HTTP date | Both are HTTP |
| A redirect to a local page given as a path or as an absolute URL on the server's own origin | Both reach the same page |

Required where one might expect leeway: the session cookie is `Secure` even on the
loopback `http://` URL (08 says `Secure`, and browsers keep secure cookies for
loopback hosts); PKCE is used for GitHub too (08 asks for it for every provider); a
commenter's `role` in `meta` and `X-Diagrove-Role` is `commenter` (its grant's role;
it behaves as a viewer everywhere else).

### Seeded faults

The reference stub (`crates/authjudge/src/stub`) is an in-memory server written from
08 for this purpose only. Each fault removes one guard. With every guard in place it
passes all 1121 cases (none not judged); each of the 62 faults must fail at least one. The table is
`diagrove-authjudge run --seeded-faults` at the time of writing (cases failing with the
fault on; the control fails none); the permanent test runs each fault on the cases
named in `stub::fault::caught_by`.

| Fault | What it removes | Cases failing | Rows |
|---|---|---|---|
| `csrf-not-checked` | State-changing browser requests are accepted without the X-Diagrove-CSRF header | 29 | S3 |
| `origin-not-checked` | A foreign Origin is accepted on state-changing browser requests | 14 | S3 |
| `state-not-checked` | The callback does not compare `state` with the browser's state cookie | 2 | S2 |
| `state-reusable` | A `state` value stays valid after its callback | 1 | S2 |
| `nonce-not-checked` | The ID token's nonce is not compared | 2 | S2 |
| `no-pkce` | No PKCE challenge or verifier is sent | 3 | S2 |
| `signature-not-checked` | The ID token's signature is not verified | 2 | S2 |
| `issuer-not-checked` | The ID token's issuer is not compared | 1 | S2 |
| `audience-not-checked` | The ID token's audience is not compared | 1 | S2 |
| `expiry-not-checked` | An expired ID token is accepted | 1 | S2 |
| `unverified-email-accepted` | An unverified email creates or links an account | 9 | S1 S2 |
| `github-any-verified-email` | GitHub: a verified email that is not the primary one counts | 1 | S2 |
| `no-email-linking` | A new identity with an existing account's verified email gets a second account | 2 | S2 S3 |
| `open-return-to` | `return_to` may name another site | 6 | S2 |
| `signup-mode-ignored` | Signup behaves as `open` whatever the mode | 3 | S2 |
| `pending-grant-not-claimed` | A pending grant stays pending after the first sign-in with its email | 17 | S1 S2 |
| `blocked-domain-ignored` | Blocked domains change nothing | 3 | S2 S6 |
| `admin-not-checked` | Admin routes accept any signed-in user | 97 | S1 S2 |
| `viewer-may-save` | A viewer may save a new version | 12 | S1 |
| `editor-may-share` | An editor may add grants | 18 | S1 |
| `forbidden-instead-of-not-found` | 403 instead of 404 for a document the caller cannot see | 50 | S1 S5 |
| `tokens-not-scoped` | A token's document list is ignored | 8 | S1 |
| `read-token-may-write` | A read token may save and create | 4 | S1 |
| `token-on-session-routes` | Session-only routes accept agent tokens | 28 | S1 |
| `revoked-token-works` | A revoked token still works | 37 | S1 |
| `expired-token-works` | An expired token still works | 37 | S1 |
| `token-in-response` | The token list shows the token itself | 1 | S6 |
| `token-in-audit` | The token is written to the audit row of its creation | 2 | S6 |
| `token-in-log` | The Authorization header is written to the log | 1 | S6 |
| `logout-keeps-session` | Sign-out clears the cookie but keeps the session | 1 | S3 |
| `no-idle-expiry` | Sessions never expire when idle | 1 | S3 |
| `no-absolute-expiry` | Sessions in use never expire | 1 | S3 |
| `cookie-not-httponly` | The session cookie lacks HttpOnly | 1 | S3 |
| `disable-keeps-sessions` | Disabling an account leaves its sessions working | 38 | S1 S3 |
| `quota-not-enforced` | The document-count quota is not enforced | 1 | S4 |
| `byte-quota-not-enforced` | The byte quota is not enforced | 3 | S4 |
| `quota-refusal-changes` | A request refused for quota still creates the document | 2 | S4 |
| `no-size-cap` | Saves and uploads over 10 MB are accepted | 4 | S4 |
| `no-rate-limit` | Saves are not rate limited | 1 | S4 |
| `no-retry-after` | 429 answers carry no Retry-After | 6 | S4 |
| `stale-save-accepted` | A save made from an older version is accepted | 1 | S1 |
| `view-link-after-revoke` | A revoked view link still opens the document | 1 | S1 |
| `public-links-ignored` | View links work signed out when public links are off | 1 | S1 |
| `edit-link-gives-viewer` | An edit link gives a viewer grant | 7 | S1 |
| `deletion-keeps-tokens` | A deleted account's tokens keep working | 1 | S5 |
| `disabled-owner-docs-readable` | Grantees still read documents whose owner is disabled | 2 | S1 S5 |
| `export-stale` | The export holds each document's first version | 1 | S5 |
| `purge-early` | A deleted account's documents are purged after 1 day | 2 | S5 |
| `no-purge` | A deleted account's documents are never purged | 1 | S5 |
| `image-readable-by-anyone` | Images are served to any caller | 4 | S1 |
| `svg-without-csp` | SVG images are served without the sandbox policy | 1 | S1 |
| `audit-misses-sign-in-failure` | Refused sign-ins are not audited | 26 | S6 |
| `grant-conflicts-accepted` | a grant to the owner's own email or a second grant for the same email is accepted | 1 | S1 |
| `commenter-may-save` | a commenter can save, as if an editor | 4 | S1 |
| `deleted-invite-admits` | deleting an invite does not stop it admitting the email | 1 | S2 |
| `disabled-user-token-works` | a disabled user's tokens keep working | 1 | S1 |
| `public-route-refuses-dead-token` | A public route answers 401 to a revoked or expired token instead of ignoring it | 12 | S1 |
| `scoped-token-may-create` | An edit token limited to a list of documents can create a document | 1 | S1 |
| `token-may-not-rename` | An edit token cannot rename a document it covers | 2 | S1 |
| `token-may-delete` | An edit token on the owner's account can delete a document | 2 | S1 |
| `token-may-read-grants` | A token can read a document's grants | 3 | S1 |
| `token-may-read-links` | A token can read a document's links | 3 | S1 |

### What this cannot detect

- Anything outside the contract: the editor's own behaviour, the WebSocket and MCP
  endpoints (not built), what the editor's page does once loaded (it is only fetched
  and compared with the refusal page).
- Guards the contract does not state precisely enough to judge: the not-judged cells
  above, the exact status of the tolerated answers, whether a refused grant row stays
  listed after a deletion, what unblocking a domain does, whether tokens of a
  re-enabled account work again, `POST /api/test/purge`.
- Limits as configured: whether each `DIAGROVE_RATE_*` value is honoured exactly
  (only that a limit is reached within `--rate-attempts` and lifts for others), the
  window sizes, `Retry-After` accuracy, the per-IP limit across all requests (set out
  of reach), the document-creation bucket (the document quota of 5 is reached first).
- Timing: session expiry to the minute (the
  cases sit three hours either side of 14 days and a day either side of 30), the
  10-minute life of a sign-in state, the audit's one-year retention, concurrent
  requests and races.
- Secrets the judge never sees: a leak of another person's token, of the session
  secret or of the database password; secrets written somewhere other than responses,
  the audit and the captured log; a secret transformed before it leaks (hashed,
  split, encoded).
- Security outside sign-in and permissions: TLS, response security headers, XML and
  image parsing, the content of stored files, the backup procedure.
- Real providers: the fakes follow the published flows, but Google, Microsoft,
  Keycloak and GitHub each have quirks the fakes do not reproduce (key rotation, `kid`
  absent, multiple audiences, GitHub's form-encoded token answer unless asked for
  JSON; the fake GitHub answers in the form the request asks for).
- A server that behaves differently because it is in test mode: the judge only sees
  the instance with `DIAGROVE_TEST_CLOCK=1`.
- The seeded faults prove that each kind of mistake is seen where the stub makes it,
  not that the cases reach every route where a real server could make it.

## Collaborative editor with server

Judged against the sync contract in 08 ("Sync protocol contract", "Presence", "Version
history", the fifth amendment), written 2026-12-21 before the server or the editor's
sync client exist. Two independent harnesses (D18), both built:

- **EV-19, the protocol judge**: `crates/syncjudge`, binary `diagrove-syncjudge`. It
  drives a real server over HTTP and the WebSocket only, with its own clients. It may
  use `diagrove-replica`, `diagrove-model` and `diagrove-compat-drawio` as client
  libraries (they are the shared document model, judged elsewhere), and Loro directly
  to write updates no honest replica would. It does not read `crates/server`,
  `crates/store`, the migrations, or the editor's sync client. It signs its users in
  through its own fake identity provider, as `diagrove-authjudge` does, and reuses that
  judge's `env` and launch arrangement (`DIAGROVE_TEST_CLOCK=1` and the fifth
  amendment's test routes).
- **EV-31, the editor judge**: `crates/editorjudge`, built 2026-12-21. A scripted sync
  server (`diagrove-editorjudge`, Rust on `std::net`, real Loro updates through
  `diagrove-replica`) and browser cases (`browser/judge.mjs`, Playwright) that load any
  built editor directory against it and check what the editor does on each message and
  close code. Written from 08, 10-ui and 12-evals; it does not read `crates/app/src` or
  the real server.

| ID | What is verified | Eval | Oracle | Metric | Gate |
|---|---|---|---|---|---|
| C1 | Replicas converge | Randomised runs (below): N clients of mixed roles edit concurrently through a fault proxy that delays, cuts and stalls connections, while clients duplicate, reorder and replay their own frames and the server is killed and restarted; then the faults stop and every client reconnects. Implemented: 2 and 5 socket mixes (20 and 50 with `--heavy`), `--runs` per mix, a proxy per client, kills with `--server-cmd`, grants lowered and raised, saves and restores; O1 to O6 (O7 in C5). | O1 to O6 below | Runs failing any of O1 to O6 | Zero |
| C2 | Merges keep what people meant | Scripted concurrent pairs through the server (move against restyle, move against resize, delete against edit, delete against connect, reparent against reparent into a cycle, group against move, label typing in one label, page removal against edits on it, undo of a delete against an edit). Implemented: the nine pairs, each against 03's rule and an offline merge of the same updates. | The merged document written with each scenario from 03's merge rules | Scenarios matching | Zero mismatches (03 decides every scenario) |
| C3 | Nothing acknowledged is lost; the server holds up | Durability: SIGKILL at random moments, during compaction and during a history trim, then restart; load: documents, sockets and update rates stepped up to the A14 limits. Implemented: kills after acks, at random moments and after compaction (with `--server-cmd`), a trim with a stale client reset, a load step with latency; memory not measured. | O4; after restart the state equals the acknowledged state; latency and memory measured | Acknowledged updates lost; ack latency p50, p95, p99; broadcast latency; server memory per document | Zero lost; latency and memory thresholds after baseline (D20) |
| C4 | Shared content cannot attack a reader | Hostile documents opened live by a second user: script and event-handler payloads in labels, links and metadata; external references in images and stylesheets; entity expansion and oversized input arriving as CRDT updates rather than files. Implemented: the server's side (payloads verbatim, `nosniff`, no fetch of named URLs, no entity expansion, oversized updates refused); the editor's side is EV-31. | None. Invariants: no script from a document executes; the client fetches nothing a document names without consent | Payloads succeeding | Zero |
| C5 | History is trustworthy | Property runs over sealing, naming, thinning (test clock), restore and save, with live editing in between. Implemented: numbering, checkpoint and last-socket seal, naming, restore, authors, thinning, the 100 cap, access; one case not judged (the latest of an hour). | O7 below | Counterexamples | Zero |
| C6 | The handshake and frames are as written | Every rule of "Route and authentication", "Frames", "Handshake", "Updates, acks and nacks" and "Close codes", one case each: refusals before the upgrade and their order, subprotocol, `hello` timing and shape, `welcome` fields, the sync frame, acks in order, `log_seq` null for a duplicate, `nack` `gap` for an update sent before its predecessor, close codes for each cause, keepalive. Implemented: one case per rule, 48 cases; two not judged (`seq` skipping, a long `client`). | 08 | Cases matching | Zero mismatches |
| C7 | Refused updates never land | Each validation rule V1 to V7 broken alone by a raw Loro update from an editor; updates from a viewer, a commenter, a read token, an anonymous view link, after a role was lowered, under another socket's peer, under a retired peer. Implemented: V1 to V7 alone, read-only senders of each kind, foreign and retired peers, snapshots, order of checks, a losing operation; the V6 code not judged. | `reject` with the code of the first failing check, close 4409, the peer retired; O5 | Cases matching; leaked operations | Zero of either |
| C8 | Access changes reach open sockets | Grant lowered, raised and removed; link revoked and expired (test clock); token revoked and expired; sign-out; idle expiry; account disabled and deleted; document deleted; owner disabled. Implemented: the table of "Roles during a session", 15 cases. | The table in "Roles during a session": the `role` message or close code within 1 s | Cases matching | Zero mismatches |
| C9 | Presence is ephemeral and honest | Presence from each role; spoofed fields (`user`, `colour`, `kind` in a client message are ignored); anonymous sockets; rate (a client sending 100 per second); join and leave; a document reopened after everyone left. Implemented: 19 cases, including 100 a second and a reopened document. | 08 "Presence": delivery within 1 s, at most 10 per second per sender, identity from the server, colour rule, nothing in any version, export or snapshot | Cases matching | Zero mismatches |
| C10 | Limits hold | Each row of "Limits (M3-11, A14)" reached and passed by one. Implemented: every row, 14 cases. | 08 | Cases matching | Zero mismatches |
| C11 | Saves and live sessions agree | HTTP reads, `PUT` with current and stale `If-Match`, account export and document list during live editing; a document saved before it was ever opened live; a body that does not round-trip byte for byte. Implemented: 13 cases, including the account export. | "Whole-document saves alongside live sessions": seal before content reads, 409 on any live edit since the client's version, a save reaching live clients as an update, the list not sealing | Cases matching | Zero mismatches |
| C12 | The editor follows the protocol | EV-31: the editor against the scripted server (`crates/editorjudge`); 19 cases, 20 with `--long` | Below | Cases matching | Zero mismatches; the reference client passes all and each of its 22 seeded faults fails at least one |
| C13 | A document's images follow it | 08 "Images (M3-10)": which images are in a document's set (uploads, at once; images retained versions' text refers to, through live updates and saves), recomputation when versions are thinned and when the document is deleted, reading for each role, token and outsider, uploading for each role, quota (a repeated upload, an upload past the quota, images counted at the seal); with 08's seventh amendment, references joining only at the seal and only from writers who could read the image (by a document they view, by having uploaded it, a token within its documents), uploads kept until deletion, the view-link image route, each distinct image counted once against the owner. Implemented (EV-19): 19 cases. | 08 | Cases matching | Zero mismatches |

### Randomised runs (C1)

A run is a seed, a document (empty, or a file from `corpus/judge/roundtrip`), a client
mix and a fault plan. Client mixes cover 2, 5, 20 and 50 sockets: editors by session,
editors by `edit` token (agents), several tabs of one user, viewers, commenters,
anonymous view-link readers, a read token, and one editor that occasionally sends an
invalid update (C7's kinds, chosen at random). Editors apply random operations through
`Replica::apply` and `transact` (the judge's own generator over every `Op`, with undo
and redo), at rates up to the A14 limit.

Faults, each with a probability in the plan:

- The proxy between each client and the server delays frames (0 to 500 ms), cuts the
  connection at a random byte in either direction (so an update can arrive with its ack
  lost, or not arrive at all), and stalls a connection past the 45 s keepalive (stalls
  run in their own plans, in real time).
- Clients send some update frames twice, send a later update before an earlier one,
  replay an old update after reconnecting, and import the server's frames shuffled and
  duplicated (the payloads must not depend on order).
- Partitions: a group of clients is cut off for longer than the 10 s grace while the
  rest keep editing; the cut-off clients keep their unsent changes and reconnect.
- The server is killed (SIGKILL) and started again from the same database.
- Role changes, `PUT` saves and restores made over HTTP during the run.

Quiescence: the faults stop, every client that was not reset reconnects until it has a
`welcome`, sends what the server lacks and has every update acknowledged, and no frame
has been sent for 2 s. Then one fresh client connects with `vv` null.

### Oracle

- O1 Convergence: every client and the fresh client have equal version vectors
  (`Replica::same_state`) and equal documents (`Replica::document()`).
- O2 The server agrees: `GET /api/documents/{id}` imports to that document; when the
  latest version is not of kind `create` or `save`, its text equals
  `diagrove_compat_drawio::export` of the document byte for byte; `ETag`, `meta.version`
  and `GET /api/test/documents/{id}/storage` agree, with `unsealed` false after the read.
- O3 Invariants: on the converged document, 03 "Invariants" (one root per page, every
  other element's parent exists, no cycles; a terminal may name a missing element only
  where concurrent edits made it so), and `rebuilt_document() == document()`.
- O4 No acknowledged update lost: every change of every acknowledged update, kills
  included, is in the final version vector.
- O5 No refused update lands: no change of a rejected update, and nothing written by a
  read-only socket, is in any client's or the fresh client's version vector, in any
  later update frame, or in any version's text; each rejecting socket was closed 4409.
- O6 No silent loss: every change made by a client that was never reset is in the final
  state, acknowledged or not, since such a client resends until acknowledged.
- O7 History: version numbers increase by 1 and are never reused; a version's text
  never changes once sealed (read before and after); a restore makes a new version
  whose text imports to the restored version's document; retained versions are exactly
  those "Retention" names at each test-clock step; every principal that edited appears
  in the `authors` of a retained version, agents with their token.

### Metrics and gates

Per run and in total: runs, operations, faults of each kind, runs failing each of O1 to
O7, acknowledged changes lost, refused changes leaked, close-code mismatches, time from
quiescence to convergence, ack and broadcast latency percentiles, server memory. The
correctness gates are zero and fixed now (they follow from the contract, not from a
baseline); the latency, memory and time-to-converge gates are set by the owner from the
first baseline (D20). A failing run is kept with its seed, plan and a frame log, and is
replayable with `diagrove-syncjudge run --seed`.

### Seeded faults

As for EV-30, a reference stub inside the harness (in-memory, written from 08 for this
purpose only) passes every case, and each seeded fault, which removes one guard, must
fail at least one. At least: `ack-before-commit`, `broadcast-before-validate`,
`viewer-may-write`, `read-token-may-write`, `no-peer-check`, `retired-peer-accepted`,
`no-container-check`, `no-type-check`, `schema-writable`, `passthrough-writable`,
`layer-rules-unchecked`, `winning-ops-only` (checks only the operations that win),
`gap-imported` (a pending update acknowledged), `echo-to-sender`, `duplicate-logged`
(a duplicate gets a new `log_seq` and is broadcast), `compaction-drops-tail`,
`snapshot-before-log` (restart loads the snapshot without the log after it),
`no-seal-on-read`, `put-ignores-live-edits`, `restore-rewrites`, `thinning-drops-named`,
`presence-spoofable`, `presence-persisted`, `revoked-grant-keeps-socket`,
`origin-not-checked`, `no-frame-cap`, `no-update-rate`, `no-socket-cap`.

The stub has these 28 and 38 more, twenty of them for C13 (listed in `crates/syncjudge/README.md`).

### Running the protocol judge

Against a server (the owner runs this at merge; the judge's author never has):

```bash
cargo build --release -p diagrove-syncjudge -p diagrove-server
target/release/diagrove-syncjudge env --public-url http://127.0.0.1:8080 --out judge.env
# add DIAGROVE_DATABASE_URL (an empty database), DIAGROVE_DATA_DIR, DIAGROVE_STATIC_DIR
# and DIAGROVE_SESSION_SECRET to judge.env, then:
target/release/diagrove-syncjudge run --env judge.env --server-log server.log \
  --server-cmd target/release/diagrove-server
```

`env` writes the auth judge's settings and `DIAGROVE_RATE_SYNC=120/60`. With
`--server-cmd` the judge starts the server, kills and restarts it where a case needs
that; without it, the server is started by hand and the kill cases are skipped. The
summary ends `N of M cases pass; F fail; U not judged`. Against the stub:
`run --stub [--fault <name>]...`, `run --seeded-faults`; `cargo test -p
diagrove-syncjudge` runs the control and every fault. Options, the not-judged cases and
what was found while writing it are in `crates/syncjudge/README.md`.

### EV-31: the editor against a scripted server

The judge's server speaks the contract from a script per case; the editor is driven in
a browser on WebGPU and WebGL2, as the existing browser tests are. Cases: the upgrade
offers `diagrove-sync.1` from the page's origin; the first frame is `hello` with null
`vv` and `peer` on a first open and the replica's own on a reconnect; nothing before
`welcome`; presence at most 20 per second; updates under the given peer; unsent
changes sent after `welcome` and none sent while read-only; "Saved" only after every
ack; a `nack` answered by `updates_since(vv)`; editable for 10 s after a drop, then
read-only with the count of unsaved changes, then editable again after `welcome`; the
backoff schedule; 4409 answered at once with a fresh replica and a notice, the refused
and later changes gone and not replayed; `role` lowering making it read-only and raising
making it editable; 4401, 4403, 4404, 4413, 4426 ending reconnection with the right
notice; leaving with unacknowledged updates asking first; others' cursors, selections
and follow mode drawn from `presence`, `join` and `leave`.

Built (2026-12-21) as `crates/editorjudge`; how to run it, the cases with the section
each checks, and what it needs from the editor's check handle are in its README.
Cases: upgrade and first `hello`; updates under the welcomed peer with `seq` from 1;
remote edits and a restore made elsewhere reaching the editor; "Saved" only after
every ack; `nack` answered; `role` lowering and raising; Ctrl+S sending no `PUT` on a
live document; presence shape and rate; the unload prompt; `meta` after a refused
upgrade; reset after `reject` and 4409; 4401, 4403, 4404, 4413 and 4426 each ending
reconnection with a notice and refusing edits; a newer `schema` in `welcome`; the
grace period end to end; the backoff schedule with its restart and the 5 s floor after
4503; keepalive `ping` (`--long`). The judge reads the editor only through
`window.diagrove.state()` (`dirty`, `can_undo`, notices), `command("select a")`, the
keyboard, and what reaches the scripted server.

Not judged, because 08 and 10-ui do not decide them: the drawing of others' cursors
and selections, follow mode and agents (no editor state for them is specified, and the
canvas cannot be read); the history panel (10-ui has no section for it yet); what
Ctrl+S shows; notice wording beyond the words 08 gives ("sign in again", "access
removed", "reload", the count of unsaved changes); what the editor does after a
refused upgrade whose meta answers 404; the backoff tail and the 45 s silent-socket
rule.

As for EV-30, the judge carries a reference client (`reference/`, a page following
08 whose replica sits behind the scripted server's `/ref/` routes) that passes every
case, and 22 seeded faults, each removing one behaviour, that each fail at least one
case (`judge.mjs --all-faults`): `no-subprotocol`, `hello-keeps-vv-null`,
`send-before-welcome`, `presence-unthrottled`, `wrong-peer`, `seq-from-zero`,
`saved-before-ack`, `ignore-nack`, `no-grace`, `grace-forever`, `no-unsaved-count`,
`edit-while-readonly`, `no-backoff`, `reset-replays`, `reset-keeps-replica`,
`no-reset-notice`, `role-ignored`, `reconnect-after-fatal`, `no-unload-prompt`,
`ctrl-s-puts`, `remote-ignored`, `no-meta-after-refusal`.

### What this cannot detect

- A mistake shared by the judge and the product through `diagrove-replica` or Loro
  (merge semantics, encodings): both sides use them, so a bug there converges wrongly
  everywhere. C2's scenarios written from 03 and the replica's own property tests are
  the checks there.
- Merge intent outside C2's scenarios.
- Several server nodes (not supported, A10).
- Timing to the millisecond: "within 1 s" is checked with a margin of 250 ms; the
  keepalive and the 10 s hello timeout only by real-time stall cases.
- The editor's drawing of remote edits beyond what EV-31 reads from its state, and its
  history panel (10-ui, when written).
- Load beyond the A14 limits, or on hardware unlike the reference machine.

## Agent API

| ID | What is verified | Eval | Oracle | Metric | Gate |
|---|---|---|---|---|---|
| A1 | An agent can do real tasks | Agent task evals: each task in `eval/fixtures/agent-tasks.tsv` is given to an agent with the API or MCP tools and a starting diagram | The task's acceptance criteria, checked by a program against the resulting document; rendered before and after for review | Tasks passing; tool calls and tokens per task | Threshold to be set after baseline |
| A2 | The API does what it documents | Black-box suite `agentjudge` against a running server, written from 09 "Agent API contract" alone by a session that does not read the server (D18): G1 pages and elements, G2 outline (format, escaping, order), G3 image and export (type, size for `scale`, `ids` and `region`, the pixel cap, the empty picture; that the picture changes when the document does; pixels are not compared with a renderer, which the Viewer rows judge), G4 batch (every operation, atomicity, ids created in the batch, `if_state`, every refusal code, malformed bodies, limits), G5 layout invariants (no overlap, spacing, direction, determinism, forest refusal), G6 live effects (a socket sees the batch as one update; agent presence join, selection and leave; attribution in the sealed version; the audit row), G7 MCP (handshake, tool list and schemas, each tool against its route, errors as `isError`, bearer-only authentication) | The contract | Checks passing, per group | Zero failing; seeded faulty servers prove each group catches its fault |
| A3 | An agent cannot exceed its grant | In `agentjudge`, G8: every agent route and MCP tool by owner, editor, viewer, commenter, stranger and signed out, `read` and `edit` tokens (all documents and listed ones), revoked, expired and unknown tokens, a disabled user, a document that is read-only for its size; CSRF for sessions; the save rate per user | None. Invariants: a token acts only within its documents and role; an agent's edits pass the same validation as a person's (08 V1 to V7) | Violations | Zero |

### The agent judge (A2, A3)

`crates/agentjudge`, binary `diagrove-agentjudge`: 119 cases in the groups G1 to G8
(11, 12, 12, 39, 12, 10, 10 and 13), each citing the sentence of 09 or 08 it checks. It
is launched as the auth and sync judges are, and shares their fake identity provider,
test clock and test routes:

```bash
cargo build --release -p diagrove-agentjudge -p diagrove-server
target/release/diagrove-agentjudge env --public-url http://127.0.0.1:8090 --out judge.env
# add the database, data and static directories and the session secret, start the
# server with the file, then:
target/release/diagrove-agentjudge run --env judge.env
```

`env` writes the auth judge's settings with `DIAGROVE_RATE_SAVE=120/60`,
`DIAGROVE_RATE_CREATE=60/60`, `DIAGROVE_RATE_TOKEN=600/60`, `DIAGROVE_RATE_SYNC=120/60`
and `DIAGROVE_QUOTA_DOCUMENTS=50`. The run needs `GET` and `POST /api/test/clock`,
`GET /api/test/audit` and `GET /api/test/documents/{id}/storage`. Reports go to
`parity-out/agent`; `--fast` leaves out the one real-time case (the 30 s of an agent's
presence). The crate's README has the options, what each group checks and what is not
judged.

The judge is proven on a reference stub inside the crate (`src/stub`, in memory, with
its own small layout and a renderer of coloured boxes) and 90 seeded faults, each
bending one rule and caught by a case of its own group (G1 9, G2 9, G3 11, G4 13,
G5 12, G6 12, G7 11, G8 13): `diagrove-agentjudge run --seeded-faults` prints the
table, and `cargo test -p diagrove-agentjudge` runs the control on every case and each
fault on its group. Against the server (2026-12-24): 119 of 119.

## Mermaid (being built)

| ID | What is verified | Eval | Oracle | Metric | Gate |
|---|---|---|---|---|---|
| M1 | Sources parse as upstream parses them | Upstream parser test cases, and the examples in `eval/fixtures/mermaid/`, as structural tests | The node, edge and label structure upstream Mermaid extracts from the same source | Sources whose structure matches | Threshold to be set after baseline, per diagram type |
| M2 | Layout reads as the same diagram | Structural comparison of rendered output | Upstream Mermaid's SVG for the same source. Not pixel parity: rank order, containment, edge endpoints and label placement relative to nodes | Diagrams matching on each relation | Threshold to be set after baseline |
| M3 | Bad source fails cleanly | Fuzzing of the parsers | None. Invariants: no panic; an error names a line; a live block with bad source keeps its last good geometry | Crashes | Zero open |

| M4 | Live blocks expand, round-trip and detach as the contract says | Files with live blocks through `diagrove convert`, `export`, `apply` and `mermaid --block` | The rules of 06 "Contract (M5, second round)": expansion (fit, tree, roles, refused source), the file form and its reading, `Detach`, determinism, limits | Cases passing | All; judge built (M5-11), not yet run against the builders' work |
| M5 | Native shapes export to a flowchart source as the contract says | `.drawio` files written for the judge through `diagrove to-mermaid`, the result read by `diagrove mermaid --structure` and by upstream Mermaid | The rules of 06 "Contract (M5, fourth round)": what is exported, IDs, text and escaping, the source form, shapes and links, what holds, exit statuses and determinism | Cases passing | All; judge built (M5-13); 16614 of 16614 against the build (2026-12-27) |

Against the build (2026-12-25): 6647 of 6647 (M4 3335 of 3335; 6371 on first contact).

Fourth round (06 "Contract (M5, fourth round): export of native shapes", 2026-12-27):
stage M5 is judged by the same judge, from that section alone and through the command
line only (M5-13). It has 4370 cases in 23 areas, which brings the judge to 16614:

```bash
cargo build --release -p diagrove-cli -p diagrove-mermaidjudge
target/release/diagrove-mermaidjudge run --diagrove target/release/diagrove --only M5
```

`--only` also takes an area of the table below or part of a case name; `--only earlier`
and `--only third` are M1 to M4 as before and leave M5 out.

The contract fixes the bytes, so the main check is exact. The judge exports 541 pages
it holds itself and compares the output byte for byte with the source its own
implementation of the rules gives (`crates/mermaidjudge/src/stub/export.rs`, written
from the contract, reading the file with the judge's own reader). 38 pages are files
written by hand with the source expected beside them
(`corpus/judge/mermaid/export/*.drawio`, `.mmd`, `.err`; `.page` for two live blocks not in the form Diagrove writes), and 310 are made from tables
written by hand in the judge (every row of the shape table and every pair of rows in
both orders, every combination of `dashed`, `startArrow` and `endArrow` over eleven
arrow names, 158 labels with the text each must give on a node, a group and an edge,
two texts with an icon form);
`cargo test` holds the implementation to both. The other 193 take their expected
source from the implementation alone: 73 pages on one rule each, and 120 mixed from a
fixed seed (layers, nested groups, label shapes, live blocks, hidden and collapsed
elements, edges with every kind of end, edges and label shapes anywhere in the
document order). Each page gives one case in the area of its rule and one in
each of six areas that hold for every page; the two pages with an icon form
(`fa:fa-name`), which "What holds" does not cover, are judged by their bytes and have
no case in `x-readback` and `x-upstream`.

| Area | Cases | What is judged |
|---|---|---|
| `x-classify` | 34 | label shapes, groups, nodes, shapes whose only children are edges, live blocks (as the document holds them and in their file form, always a node), shapes below a label shape or a live block (not exported, their edges left out), layers, hidden and collapsed elements, nesting to 40 levels |
| `x-ids` | 10 | `n1`, `g1` in document order, nodes and groups counted apart, the IDs of the file not used, shapes that are not exported not counted |
| `x-form` | 12 | the first line, indentation, edges after everything in document order, an empty page |
| `x-shapes` | 99 | every row of the shape table and its first-match order |
| `x-links` | 53 | every link form, dotted lines, stroke width not looked at, edges written the other way round, marks of two different kinds written with the end mark alone |
| `x-left-out` | 21 | every kind of edge that is left out, and the ones that are not (to a group, to itself) |
| `x-edge-text` | 19 | an edge's own text and its label shapes' in document order, empty ones skipped |
| `x-html` | 76 | each construct of an HTML label, the references, and labels that are not HTML |
| `x-space` | 37 | spaces, tabs, line breaks, control characters, empty texts |
| `x-escape` | 59 | every escaped character on a node, a group and an edge, and characters that stay |
| `x-mixed` | 121 | the pages mixed from a seed, and a hand-written flowchart |
| `x-stderr` | 541 | standard error is the `left out edge <id>` lines in document order and nothing else |
| `x-readback` | 539 | `diagrove mermaid --structure` reads from the output the structure "What holds" describes |
| `x-upstream` | 539 | upstream Mermaid 13.0.0 read the same structure from the expected source |
| `x-same` | 541 | a second run gives the same bytes |
| `x-lines` | 541 | UTF-8, every line ended by a line feed, no trailing spaces, the first line |
| `x-output` | 541 | `-o` writes the bytes that are printed without it, and standard output is empty |
| `x-command` | 20 | `--page` on a file of three pages, pages that do not exist, files that cannot be read: exit status 1, nothing on standard output, no file written or written over |
| `x-roundtrip` | 156 | each flowchart of the corpus the last bullet of "What holds" covers, through `diagrove mermaid -o` and `to-mermaid`, compared by labels, containment, lines and marks (not the label of an edge between a subgraph and a node inside it; marks of two different kinds as the end mark alone) |
| `x-roundtrip-shapes` | 156 | the same, by node shape |
| `x-roundtrip-detached` | 156 | the same after `diagrove mermaid --block` and `diagrove apply` with `Detach` |
| `x-robust` | 89 | malformed files: answered with exit status 0 and a well-formed source that `mermaid --structure` accepts, or 1 with a message; never a crash or a panic |
| `x-huge` | 10 | pages of megabytes (20,000 nodes and edges, nesting 300 and 3,000 deep, a label of 2 MB): answered within 30 s; the source is not read back |

The upstream oracle is the script of M1: `diagrove-mermaidjudge export-sources` writes
the expected source of every page to `corpus/judge/mermaid/export/sources.json`,
`scripts/reference/mermaid/run.sh` gives each to upstream in the container and writes
what it extracts to `export/upstream.json`, and both files are kept, so a run needs no
container. Upstream refuses none of the 539 sources and reads each as the contract
says, a quoted text that ends in `=` among them (`main`'s parser reads that one
otherwise today; 06 corrects it in this round).

The reference stub answers `to-mermaid` too, and 123 seeded faults, each bending one
rule of the fourth round and caught by a case of M5, bring the total to 479. Against
`main` before the builder's work (2026-12-27), where the export prints the first line
alone: 2176 of 4370, the cases a source without nodes passes (lines, the same bytes
twice, `-o`, an empty standard error, failures, malformed and huge files); M1 to M4
stay at 12244 of 12244.

The questions the judge asked are settled in 06, "Settled before integration
(2026-12-27)", and the judge follows it. Not judged, as that section lists: upper-case
tags, elements never closed, a `<` that starts no tag, references without `;` or to
invalid code points, HTML comments, a literal U+00A0 and other Unicode spaces, U+0080
to U+009F, a style key given twice or in another case, an element under a layer that
is neither a shape nor an edge; reading back a text with an icon form or groups
nested deeper than 100; in the round trip, a source whose edge style sets
`stroke-dasharray`. Compressed pages are not judged either: the judge's reader reads
plain pages.

Third round (06 "Contract (M5, third round)", 2026-12-26): M1 to M4 are extended to
class, state and ER diagrams by the same judge, from that section alone (M5-12). The
judge has 12244 cases, 5179 of them about the three types:

| Stage | Earlier | Class | State | ER | Mixed | Third round |
|---|---|---|---|---|---|---|
| M1 | 290 | 96 | 74 | 56 | | 226 |
| M2 | 2685 | 945 | 710 | 511 | | 2166 |
| M3 | 329 | 124 | 93 | 93 | 5 | 315 |
| M4 | 3761 | 967 | 804 | 696 | 5 | 2472 |
| All | 7065 | 2132 | 1681 | 1356 | 10 | 5179 |

Against the build (2026-12-26): 12244 of 12244 (12240 on first contact).

Against the build (2026-12-27, with stage M5): 16614 of 16614 on first contact (M5 4370 of 4370).

```bash
cargo build --release -p diagrove-cli -p diagrove-mermaidjudge
target/release/diagrove-mermaidjudge run --diagrove target/release/diagrove               # all
target/release/diagrove-mermaidjudge run --diagrove target/release/diagrove --only third   # class, state, ER
target/release/diagrove-mermaidjudge run --diagrove target/release/diagrove --only earlier # the first two rounds
```

`--only` also takes a stage (`M2`), an area (`m1-class`, `c-ends`, `t-shapes`,
`e-attributes`) or part of a case name (`cl-`, `st-`, `er-` are the sources of one
type). M1: 226 sources written for this project (96 class, 74 state, 56 ER), each with
the structure upstream Mermaid 13.0.0 extracts, by the same container script; where
the contract's wording and upstream part, the contract stands: for 15 accepted
sources and 3 refused ones upstream cannot be the oracle at all
(`corpus/judge/mermaid/contract-only.json` names the sentence for each and
`expected/upstream-differences.json` what upstream does), and in three more the
adapter follows the contract in one field. M2: 41 areas, one per sentence of "Roles
(third round)" and "Layout (third round)" per source it applies to (class 16, state
13, ER 12), judged on the written file. M3: 59 refusals (40 `parse` with their line,
19 `unsupported`, every item the contract lists) and 256 bad sources (40 of 1 MB, 121
fragments, 18 generated, 77 mutated), among them nesting at 64 and past it. M4: every
new source as a block at one box (226 sources, six areas), six sources written for M4
at fifteen boxes with file form, round trip, `Detach` and pictures, three refused
ones, and the 256 bad sources as blocks. The five sources that asked for another type
with `classDiagram`, `classDiagram-v2`, `stateDiagram`, `stateDiagram-v2` and
`erDiagram` are retired, which takes 16 of the 6647 earlier cases with them (their
five `m3-type` and five `l-error` cases, and three mutated sources in M3 and in M4);
the other 6631 are the cases they were. One area is new for every type: `l-lengths`
(06 "Settled before integration (2026-12-26)": `startSize` and the five spacings
scale with a block), 732 cases, 434 of them on earlier sources.

The reference stub reads and lays out the three types too, and 163 more seeded faults
(M1 66, M2 78, M3 11, M4 8) bring the total to 356, each caught by a case of its own
group. Against `main` before the builders' work (2026-12-26): earlier 7065 of 7065;
third round 574 of 5179, the cases a refusal or an error element passes; 7639 of 12244
in all.

M4 is judged by `mermaidjudge` too, from 06 "Contract (M5, second round)" alone and
through the command line only. The editor's part of that contract (source panel,
last good diagram, sizes) is checked by the editor's own browser tests and by review.

The M4 part has 3335 cases in 25 areas, each citing its sentence of 06
(`diagrove-mermaidjudge run --diagrove target/release/diagrove --only M4`). The judge
writes each page itself, with a block as the document holds it or a file form as
another editor might leave it, reads what `convert` or `apply` writes with its own
reader (not `compat-drawio`, whose handling of blocks is what is judged), and compares
the block's generated elements with the natural diagram `diagrove mermaid -o` writes
for the same source. The fit rule is judged at fifteen boxes for each of 12 sources
written for M4 (among them no width, no height, a negative width, and blocks that are
not shown) and at one box for each of the first round's 290 sources: 2774 cases over
tree and order, roles, one scale, centring, font sizes, nothing else scaled, the file
form's attributes, unique IDs and the same bytes twice. The rest: refused sources and
the 100,000 byte limit (137), reading the file form, edges moved to the block, changes
to generated shapes not kept and round trips by bytes (66), `mermaid --block` (12),
the ordinary operations (13), `Detach` and its refusals (48), pictures by PNG pixels
(37), and robustness (248: 28 odd files, the 215 bad sources of M3 as blocks, five
pages of 100 blocks of 100,000 bytes within 30 s). The reference stub implements this
part of the contract too, and 73 seeded faults, each caught by a case of the area it
is seeded for, bring the judge's total to 6647 cases and 193 faults. Against `main`
when M4 was written, where the live-block functions are stubs: 309 of 3335.

M1 to M3 are judged by `mermaidjudge`, written from 06 "Contract (M5, first round)"
alone by a session that does not read the parsers or the layout (D18). It drives
`diagrove mermaid` only. Its sources are written for this project (`corpus/judge/mermaid`,
licensing rule R4); for M1 each has the structure upstream Mermaid 13.0.0 extracts from
it, produced once by a script that runs upstream in a container and kept in the
repository, so a run needs neither a network nor upstream. M2 is judged in this round by
the layout rules of the contract on the written file, not against upstream's SVG. M3
runs generated and mutated sources.

The judge has 3312 cases: M1 290 (186 flowcharts, 104 sequence diagrams, each compared
with upstream's structure and failing with the first difference by path), M2 2685 (one
per layout or role rule of the contract per source the rule applies to, and a second
run that must give the same bytes), M3 337 (122 refusals: 68 invalid sources that
upstream refuses at the same line, 40 other diagram types, 14 uses of syntax left for
later; 215 robustness sources: 29 of 1 MB, 60 fragments, 12 generated, 114 mutated).
It is proven on a reference implementation inside the crate (`src/stub`: a second
parser for both types and a small layout, run as a child process like the product) and
120 seeded faults, each bending one rule and caught by a case of its own group (M1 45,
M2 54, M3 21): `diagrove-mermaidjudge run --seeded-faults` prints the table, and
`cargo test -p diagrove-mermaidjudge` runs the control on every case and each fault on
its group. Against `diagrove mermaid`: not yet run; the parsers did not exist when the
judge was written, and the integrator runs it at merge.

## Excalidraw import (X1, X3, X4 and X5 built)

Judged against 07 "Contract (M6, first round): import", with the rulings of "Settled
before integration (2026-12-28)", by an independent suite (M6-7,
`crates/excalidrawjudge`). The export is judged by the same suite (M6-10) against 07
"Contract (M6, third round): export" and (M6-9) "Contract (M6, fourth round): shapes
as images" with its rulings of "Settled before integration (2026-12-30, fourth
round)"; see "The export (X4, X5)" below. X2 waits for
the sketch drawing round (M6-6).

| ID | What is verified | Eval | Oracle | Metric | Gate |
|---|---|---|---|---|---|
| X1 | Imported scenes keep their content | `diagrove from-excalidraw` on hand-written, generated and Excalidraw-exported scenes; the written file compared cell by cell and the notes line by line | The judge's own model of the contract, hand-written expected results, and Excalidraw's own JSON form for its SVG and PNG exports | Cases passing | All pass |
| X2 | Imported scenes look like the source | Image comparison against Excalidraw's own export | Excalidraw's PNG export. Hand-drawn strokes are randomised, so comparison is by position, bounds and colour, not strict diff | Elements within tolerance | Threshold to be set after baseline |
| X3 | Bad input fails cleanly | Cut, flipped, random and hostile input to the three input forms | None. Invariants: exit 0 with a well-formed file and only notes on standard error, or exit 1 with one line and no output; never a crash, a hang or another exit status | Cases passing | All pass |
| X4 | Exported scenes keep their content | `diagrove to-excalidraw` on hand-written and generated `.drawio` pages; the scene compared element by element and the notes line by line; hostile and cut files for the command's exit rules; the picture and the box of every shape drawn as an image held to the fourth round's rules | The judge's own model of 07 "Contract (M6, third round): export" as the fourth round changes it, and hand-written expected results | Cases passing | All pass |
| X5 | Import and export agree | Scenes through `from-excalidraw` then `to-excalidraw`, and pages through `to-excalidraw`, `from-excalidraw`, `to-excalidraw` | The two round-trip rules of the export contract's "What holds" | Cases passing | All pass |

### The judge (X1, X3)

The judge is black-box: it runs the `diagrove` binary it is given, and reads the
written file, standard output, standard error and the exit status. It does not link
against `diagrove-excalidraw` and was written from the contract and Excalidraw's
published file format alone. It reads the output with its own reader.

```
cargo build --release -p diagrove-cli -p diagrove-excalidrawjudge
target/release/diagrove-excalidrawjudge run --diagrove target/release/diagrove --out <dir> --jobs 8
```

`--only <area>` runs one area, `--only X4` one row. The time limit is 10 seconds per command
(`--time-limit`); a command that does not end in that time fails its case. The
largest inputs are a 300 MiB scene in a compressed envelope (unreadable by the 256 MiB
limit) and a 16 MiB one (readable).

| Area | Row | What | Cases | Faults seeded | Caught |
|---|---|---|---|---|---|
| `command` | X1 | Exit status, standard output or `-o`, messages, missing file | 80 | 14 | 14 |
| `forms` | X1 | PNG, SVG and JSON by content; envelope; limits; unreadable input; Excalidraw's own exports | 688 | 42 | 42 |
| `elements` | X1 | No id, deleted, duplicate, unknown type, defaults, 1e9 | 473 | 34 | 34 |
| `shapes` | X1 | Rectangle, stickynote, ellipse, diamond, embeds; radius; geometry | 411 | 24 | 24 |
| `style` | X1 | Colours, fill, dash, sketch, opacity, rotation, number form | 510 | 33 | 33 |
| `text` | X1 | Bound and standalone text, fonts, alignment, HTML labels | 470 | 35 | 35 |
| `edges` | X1 | Points, turn, curved, arrowheads, bindings, line fill | 569 | 46 | 46 |
| `images` | X1 | Data URLs, left out, crop, scale | 257 | 16 | 16 |
| `frames` | X1 | Frames, groups, parents, relative geometry | 565 | 28 | 28 |
| `order` | X1 | Order, IDs, attributes, page | 471 | 27 | 27 |
| `notes` | X1 | Wording and order of notes | 358 | 16 | 16 |
| `holds` | X1 | Every element accounted for; `info` and `convert` accept the output; three forms, one result | 350 | 7 | 7 |
| `robust` | X3 | Hostile input | 2839 | 12 | 12 |
| All | | | 8041 | 334 | 334 |

Of the cases, 133 are hand-written with their expected cells and notes written out by
hand (`corpus/judge/excalidraw/hand`), 10 are SVG and PNG files exported by the
published `@excalidraw/excalidraw` package from the judge's own scenes
(`corpus/judge/excalidraw/reference`, made by `scripts/reference/excalidraw`), and the
rest are generated at run time from seeds. The corpus is self-authored.

### Seeded faults (import)

The crate holds a stand-in for `diagrove` that implements the contract and takes one
fault at a time. `run --stub` must pass every case; `run --seeded-faults` runs each
fault on the cases of its area and every fault must be caught. Result on 2026-12-28:
the stand-in without a fault passes 8041 of 8041; 334 faults seeded, 334 caught.
`cargo test -p diagrove-excalidrawjudge` repeats both on a reduced share of the
generated cases and holds the judge's model to the hand-written cases.

### The export (X4, X5)

The same binary and the same `run` command judge
`diagrove to-excalidraw <file> [--page <n>] [-o <out.excalidraw>]` against 07
"Contract (M6, third round): export" with the rulings of "Settled before integration
(2026-12-30)" and against "Contract (M6, fourth round): shapes as images", which
replaces rule 9, with its rulings 1 to 11; `--only X4` and `--only X5` run the two rows, `--only <area>` one area.
The judge writes the `.drawio` pages itself, reads the scene with its own reader, and
does not read or link the export.

| Area | Row | What | Cases | Faults seeded | Caught |
|---|---|---|---|---|---|
| `out-command` | X4 | `--page`, `-o` or standard output, exit status, one line on failure, the same bytes twice | 113 | 18 | 18 |
| `out-cells` | X4 | Which cell becomes which element; hidden cells; arrow or line | 409 | 23 | 23 |
| `out-members` | X4 | Box, angle, colours, fill, stroke, opacity, roundness, seed, link, fixed members | 510 | 49 | 49 |
| `out-text` | X4 | Text of a label, bound texts, text shapes, fonts, alignment, sizes | 459 | 47 | 47 |
| `out-edges` | X4 | Path, attached ends, arrowheads, bindings, `boundElements` | 560 | 47 | 47 |
| `out-images` | X4 | Data URLs, `files`, scale, not embedded | 252 | 10 | 10 |
| `out-drawn` | X4 | Shapes as images: which shapes, the picture, the image element and its `files` entry, notes, edges, groups, the same bytes twice | 766 | 65 | 65 |
| `out-groups` | X4 | `groupIds`, group cells, container shapes, frames, `frameId` | 455 | 14 | 14 |
| `out-order` | X4 | Order, frames after their elements, ids, the scene's members, number form | 405 | 19 | 19 |
| `out-notes` | X4 | Wording and order of notes | 357 | 14 | 14 |
| `out-holds` | X4 | "What holds", first three rules, judged without the model | 300 | 6 | 6 |
| `out-robust` | X4 | Cut, flipped, random and hostile `.drawio` input | 1363 | 9 | 9 |
| `trip-scene` | X5 | Scene, import, export: the first round-trip rule (ruling 16) | 500 | 16 | 16 |
| `trip-page` | X5 | Page, export, import, export: the second round-trip rule (ruling 17) | 500 | 9 | 9 |
| `trip-drawn` | X5 | Pages of drawn shapes: export, import, export (id, box, angle, `files` entry, no note the second time); the import accepts the export | 400 | 7 | 7 |
| `trip-refs` | X5 | Unique ids, references resolve, the import accepts the export | 300 | 7 | 7 |
| X4 | | | 5949 | 321 | 321 |
| X5 | | | 1700 | 39 | 39 |

Of the X4 cases, 103 are hand-written with their expected elements and notes written
out by hand (`corpus/judge/excalidraw/export`), one or more for each of rulings 1 to
14; the rest are generated at run time from seeds. A scene is compared element by
element in the order written: every member the contract names must have its value,
other members are ignored; then `files`, `appState`, the form of numbers, and the
notes line by line. Numbers must be the two-decimal text the contract gives (both
neighbours within 1e-6 of a half). The round-trip and reference cases also require as
many elements as the judge's model gives, so an empty scene does not pass them.

The round trips follow rulings 16 and 17. From Excalidraw (`trip-scene`): elements
are found by `id`, a bound text by its `containerId` (the text of an edge that comes
back as a line at `<id>-label`, free); boxes and points within 0.03; a turned edge by
its absolute points; group membership as a partition. To Excalidraw (`trip-page`):
the two exports as sets by `id`, boxes and points within 0.01, `angle` within 0.0002,
and without what ruling 17 leaves out.

Result on 2026-12-30: the stand-in without a fault passes 14522 of 14522 (X1 5202,
X3 2839, X4 5181, X5 1300); 620 faults seeded (334 import, 286 export), 620 caught.
Against the `diagrove` binary of that day, whose `to-excalidraw` is a stub that
writes an empty scene: X1 5202 of 5202, X3 2839 of 2839, X4 1421 of 5181 (1363 of
them the hostile-input cases, which an empty scene satisfies), X5 9 of 1300. This
is the starting point for the export round (M6-4). Against the built export (2026-12-30,
first run): X4 5181 of 5181 and X5 1300 of 1300; 14522 of 14522 over the four rows.

Shapes as images (M6-9, fourth round). A shape of rule 9 with a width and height above
0 is expected as an `image` element with the note `shape <name> drawn as an image`.
What its picture shows is not judged. Judged from the outside, for every such shape:
the element's members; a box of two-decimal numbers that contains the cell's box
(each side within 0.01), is centred on it when the cell is turned (ruling 5) and is
at most 4096 wider or higher; the `files` entry
(`id`, `image/svg+xml`, `created` 1, a base64 data URL with padding); the picture (at
most 2,000,000 bytes, UTF-8, well-formed XML without a declaration or a DOCTYPE, a
root `svg` in the SVG namespace with `width`,
`height` and a `viewBox` of the element's size within 0.01, no `script`, no
`foreignObject`, no attribute starting with `on`, every `href`, `xlink:href` and
`url(...)` a `#id` of the picture or a `data:` URL, at least one drawing element); no
text element for the shape; no `colour not understood` and no
`label formatting is not kept`; edges clipped at the cell's box and bound to the
image; the same bytes twice. `label of an image is not exported` is accepted present
or absent where the cell's text is not empty, must be absent where it is empty, and
must be present for a text of spaces only or with `noLabel=1` (ruling 9). Where
ruling 4 leaves the answer open (a number of the style beyond 1000 either way, a
label of more than 100,000 characters) the image and the third round's rectangle are
both accepted, and no generated page has such a cell. In the
round trip (`trip-drawn`, and the drawn shapes of `trip-page`) the box agrees within
0.03 and the second export has no `drawn as an image` note; the places of edges
attached to a drawn shape are not compared, because the second export clips them at
the image's box.

Result on 2026-12-30 (fourth round, with its rulings): the stand-in without a fault
passes 15690 of 15690 (X1 5202, X3 2839, X4 5949, X5 1700); 694 faults seeded (334
import, 360 export), 694 caught. Against the `diagrove` binary on `main` of that day,
whose export still writes rule 9 shapes as rectangles: X1 5202 of 5202, X3 2839 of
2839, X4 4272 of 5949, X5 1274 of 1700; the 2103 failing cases have a drawn shape on
their page. Ruling 12 (the `shape` key wins over the tokens `ellipse` and `rhombus`)
is held in `out-cells` by a hand-written case and two faults, and in `out-drawn` by
generated shapes such as `ellipse;shape=cloud`. This is the starting point for M6-9.

### What this cannot detect

- The stand-in and the expectations share one model, so a misreading of the contract
  in the model is seen only where a hand-written case or a reference file covers it.
- What the contract leaves open is accepted either way: a group cell as a plain cell
  or as an `object` without `excalidrawId`; no background attribute or `none`; an
  absent geometry attribute that is zero; a missing `label` on the wrapper (or `value`
  on a plain cell) or an empty one; the order of attributes.
- How the result looks (X2), and the editor's opening, pasting and exporting of
  scenes.
- For the export, the contract and its rulings leave these open, and the cases stay
  away from them or accept either: whether tokens are expanded as draw.io's
  stylesheet does; the `data:<mime>;base64,<data>` form inside a style, which a style
  split on `;` cannot hold; number forms on which float readers differ (`5.`, `inf`,
  `0x10`); what is removed with an HTML comment; whether a bound text is centred on
  its shape's box before or after the box is rounded (either); the text id of an
  element whose id got a suffix; a child before its parent in the file; `containerId`
  null or absent on a text shape (either); an attached end within 1e-6 of a rounding
  half.
- Whether the scene opens in Excalidraw itself: the judge reads it by the published
  format and through `from-excalidraw`, not with Excalidraw's own code.

## Open questions

- EV-Q1: The inferred isolating file is a stand-in. It cannot credit a feature most
  files of a tier use (the default arrowhead, `html`). The judge tier should ship an
  `isolates.tsv`; whether the unit tier gets one generated with its files is undecided.
- EV-Q2: The strict text rule fails most of Diagrove's 12 px labels today: its glyphs sit
  about 0.8 px lower than draw.io's (row-profile mismatch 0.10 to 0.13 against a limit
  of 0.075; labels where the offset is under half a pixel measure 0.02 to 0.08). The
  rule is left as it is; the renderer has to move.
- EV-Q3: References exist at scale 1 only. Scale 2 and SVG references (11) would let the
  diff see sub-pixel placement.
- EV-Q4: The score's range is narrow at the bottom. If a wider spread is wanted for
  ranking, a second score over hard pixels alone is the candidate.
- EV-Q5: How V5 to V8 report into the scorecard: a `summary.json` per harness is the
  likely form.
