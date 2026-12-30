# Plain labels

Files that decide whether a label without `html=1` is placed and drawn as draw.io does
(tracker item M1-36). No cell here carries `html=1`, except the right-hand cell of each
pair in the `pair-` files, which repeats the cell to its left with `html=1`.

Written by a session that did not build the feature, from invented content, and
rendered with `scripts/reference/render.sh` (draw.io 32.8.3 in the reference
containers). Every reference was looked at, and every file was rendered twice and the
two renders compared byte for byte.

## Names

| Prefix | Isolates |
|---|---|
| `swimlane-` | The title of a swimlane: `startSize` values (also 0), `horizontal=0`, collapsed, with children, pools with lanes, a stack list, title alignment and spacing, several rows, wrapping, fonts, label positions, rotated and flipped |
| `shape-` | Shapes whose label area is not the whole box. Each file holds the shape plain, with `boundedLbl=1`, with the label at the top left and bottom right, and with its size keys changed (`extra N`). For process, callout, UML frame and triangle there is no `boundedLbl` cell |
| `position-` | `labelPosition` and `verticalLabelPosition`, all nine combinations, with `align` and `verticalAlign`, spacing, several rows, wrapping, rotation, and on shapes with a label area |
| `align-` | `align` by `verticalAlign` grids: one row, several rows, wrapped |
| `spacing-` | `spacing`, `spacingLeft`, `spacingRight`, `spacingTop`, `spacingBottom`, negative values, and spacing on shapes with a label area |
| `labelwidth-` | `labelWidth` |
| `wrap-` | `whiteSpace=wrap` with long text, explicit line breaks, long words, runs of spaces and tabs; long text without the key |
| `overflow-` | `overflow` set to `hidden`, `fill`, `width`, `block` and `visible`, each with and without wrapping |
| `rotation-`, `flip-`, `direction-` | `rotation`, `horizontal=0`, `flipH`, `flipV`, `direction` |
| `background-` | `labelBackgroundColor` and `labelBorderColor` |
| `font-` | `fontStyle` bits, `fontSize`, `fontColor`, `textOpacity`, `fontFamily` |
| `edge-` | Labels on edges: position along the edge, offsets, alignment, backgrounds, several rows, wrapping, label cells |
| `empty-` | Empty and whitespace-only labels, leading and trailing spaces and line breaks |
| `markup-` | Text that would be markup in an HTML label |
| `pair-` | The same label plain (left) and with `html=1` (right) |

## What draw.io does with a plain label

Read off the references; each line names a file that shows it.

- Placement follows the same rules as for an HTML label: the label area of the shape
  (the title bar of a swimlane, the body of a `boundedLbl=1` cylinder, note, cube,
  card, folder, document or tape, the middle of a process, the bubble of a callout, the
  tab of a UML frame), then label position, alignment and spacing
  (`swimlane-title-default`, `shape-cylinder3`, `position-vertical-bottom`).
- Without `boundedLbl=1` the cylinder, note, cube, card, folder, document and tape use
  the whole box. The callout, process, UML frame and swimlane do not need the key
  (`shape-callout`, `shape-process`).
- A UML actor without label position keys has its name drawn over the figure, not
  under it; the name under the figure comes from `verticalLabelPosition=bottom`
  (`shape-figures`).
- Without wrapping the text is drawn as SVG text, not as HTML: a left-aligned row at
  the top or bottom is pixel for pixel where the `html=1` label has it, a vertically
  centred label can sit one pixel lower, and a centred or right-aligned row is not
  snapped to whole pixels (`pair-single-line`, `pair-multiline`). With
  `whiteSpace=wrap` the label is identical to the `html=1` one (`pair-wrap`).
- `whiteSpace=wrap` wraps a plain label (`wrap-long-text`). A line break in the value
  is a row with or without the key (`wrap-explicit-breaks`).
- Runs of spaces collapse to one space, a tab is drawn as a space, and leading and
  trailing spaces are dropped (`wrap-whitespace-runs`, `empty-leading-trailing-space`).
  A leading or trailing line break is kept as an empty row
  (`empty-leading-trailing-newline`).
- A whitespace-only label is not empty: draw.io draws a mark a pixel or two wide where
  the text would be, with the label background and border around it
  (`empty-whitespace-only`). An empty label draws nothing (`empty-labels`).
- Tags and entities are text: `<b>`, `<br>` and `&amp;` are drawn as written
  (`markup-tags-literal`, `markup-entities-literal`). A wrapped label may break a row
  after `>` and after a hyphen (`markup-tags-literal`, `wrap-long-word`).
- `overflow=hidden` clips to the box and keeps the alignment, so an unwrapped centred
  row loses both ends (`overflow-hidden`, where the `html=1` label of
  `labels/overflow-*` starts at the left edge). `overflow=fill` and `overflow=width`
  behave differently from `visible` and from each other (`overflow-fill`,
  `overflow-width`).
- An edge label has a background in the page colour unless `labelBackgroundColor=none`
  says otherwise, so the line is hidden behind it (`edge-label-plain`,
  `edge-label-background`). A wrapped edge label has no width to wrap to and puts
  nearly every word on its own row (`edge-label-wrap`).
- `horizontal=0` turns the label a quarter turn left and swaps what `align` and
  `verticalAlign` mean on screen (`rotation-horizontal-0`); with a label position the
  label ends up at a corner of the shape, not centred on its side
  (`rotation-horizontal-0-positions`).
- `flipH` and `flipV` do not move or mirror the label of a rectangle
  (`flip-h-and-v`); on a shape with a label area the area follows the flipped outline
  (`flip-label-area-shapes`).
- `fontColor=none` still draws black text (`font-colour-and-opacity`).
- `labelWidth` alone changes nothing for an unwrapped label inside its shape
  (`labelwidth-values`); with `whiteSpace=wrap` it is the width the text wraps to
  (`labelwidth-wrap-and-position`).

## Measuring

```bash
cargo run --release -p diagrove-cli -- parity corpus/judge/plain-labels --out parity-out/judge-plain-labels
```
