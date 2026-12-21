# Interaction cases

Judging cases for pointer and key interactions (docs/specs/12-evals.md, "Pointer
interactions against draw.io"). Every file here was written for this purpose by the
judge (R4); nothing comes from draw.io's templates, stencils or anyone's diagrams. The
expected files are draw.io's own saves of these self-authored sources after the same
events reached its canvas.

## A case

| File | What it is |
|---|---|
| `NAME.drawio` | The source file |
| `NAME.script.json` | The events: `{"viewport": {...}, "grid": ..., "events": [...]}` in the format 12-evals defines, points in page units |
| `NAME.expected.drawio` | What the file must be after the events |
| `NAME.expected.ref.png`, `NAME.expected.pN.ref.png` | draw.io's render of the expected file, one per page |

`manifest.tsv` has one row per case: `case`, `area` (`move`, `resize`, `rotate`,
`container`, `edge-create`, `edge-ends`, `waypoints`, `edge-label`, `keys`), `page`
(the `id` of the page the script acts on, `-` for the first), `ids` (`generated` when
the gesture creates cells, whose ids are the editor's; `-` otherwise) and `what` (one
sentence: what the gesture is and what draw.io does with it).

The sources share a layout, so that the scripts can be read: a shape `A` at (40, 40),
80 by 40, its centre at (80, 60), and other shapes to its right or below; a bystander
text cell `keep` at (700, 560) with attributes the format does not define, which no
gesture reaches. Every source sets `gridSize="10"`, `grid` as its script does, and
`guides="0"` except in the guide cases.

A typical script hovers where it will press (so that draw.io's hover state is what a
person's would be), presses, moves in four steps and releases. To select a shape first
it clicks it; a script that needs a selection and is not about selecting uses the
`select` event. Handles were located with draw.io's own handlers when the case was
written: the eight sizers at the corners and side middles of the selection (outside the
shape for a small one), the rotation handle 12 pixels above and to
the right of the top-right corner, an edge's end handles at the ends of its drawn
route, a virtual bend at the middle of each segment of a straight edge, a segment
handle at the middle of each segment of an orthogonal edge, one elbow handle, and the
label handle (above the label when it would sit on a virtual bend).

## Where the expected files come from

`scripts/reference/interact.sh corpus/judge/interact` rebuilds all of them, as
`edit.sh` does for the edit cases:

1. `interact-driver.js` loads each source into the draw.io editor of the pinned
   reference container, shows the case's page and takes the file as draw.io saves it
   (the baseline). It sets the script's zoom, sends the events as real browser mouse
   and keyboard input on draw.io's canvas, and takes the file again.
2. `diagrove interactions --build-expected` writes the expected file: the source, with
   exactly what changed between the baseline and the edited save applied to it.
3. The driver loads each expected file into draw.io and saves it again;
   `--check-resaved` requires that save to equal draw.io's edited save (file stamps and
   the scroll position `dx`, `dy` apart).
4. `render.sh` renders every expected file.

The expected files are regenerated only when the reference environment's draw.io
changes; the version they were made with is 32.8.3 (the container's pinned image).

## What the cases found draw.io does

These are draw.io's behaviours as the expected files record them; an editor is held to
them (EV-29).

- **Grid snapping moves the shape onto the grid**, not by a multiple of the grid: a
  shape at (43, 57) dragged by (20, 10) ends at (60, 70). Half-way rounds up: a drag of
  15 moves by 20, a drag of -15 by -10.
- **Alt** turns off grid snapping and guides for a move, a resize and a waypoint; with
  Alt a rotation is kept to a tenth of a degree.
- **Shift** keeps a move to the axis the pointer moved further along; when both are
  equal (30, 30) it keeps the vertical one. With Shift and Alt, one axis and no snap.
  Shift on a resize keeps the proportions, from a side handle too.
- **The click tolerance** is 4 screen pixels: a 2 pixel drag changes nothing, a 6 pixel
  one moves; at zoom 0.5 a drag of 6 page units (3 pixels) changes nothing.
- **Guides** snap when the distance is less than 2 units with the grid off (1 snaps,
  2 does not) and less than half a grid step with it on; within reach they win over the
  grid.
- **Arrow keys** move a selected shape by 1, with Shift by the grid size.
- **A small shape's middle can be a connection point**: pressing the middle of a 6 by 6
  shape, or the corner of a 10 by 10 shape, starts a new edge from that point instead of
  moving or resizing; a click there selects nothing. A selected 10 by 10 shape shows only
  its four side handles, outside it, and no corner handles. A 24 by 24 shape moves.
- **Dropping a shape onto an edge splits the edge** into two through the shape.
- **Ctrl and drag** drops a copy; the copy keeps the style and goes into a container
  it is dropped in.
- **Resizing past the opposite side** does not flip the shape: it mirrors the size
  about that side. Dragging to zero leaves width 0 (written by leaving `width` out).
- **A rotated shape's resize** writes its geometry rounded to two decimals.
- **Groups and containers scale their children** when resized from a handle; a child
  resized past its container's bounds makes the container grow, and so does a child
  dropped so that it hangs over the edge.
- **Rotation** by the handle is rounded to a whole degree (`rotation=72`), with Alt to a
  tenth (`rotation=71.7`); the grid does not change that, nor does Shift.
- **Dropping into containers**: the drop target is the container under the pointer
  (the front one where two overlap, the inner one where nested), whatever the shape's
  bounds overlap. A swimlane takes a drop on its title bar. A group takes a drop inside
  its bounds. A collapsed container takes one too. Alt does not keep a shape out of a
  container. Moving the last child out of a group removes the group.
- **Edges move with their ends**: an edge whose end moves into the container that holds
  its other end moves under that container.
- **New edges** from a hover arrow or a connection point have draw.io's default edge
  style, `edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;`
  followed by `defaultLabelBackgroundColor=page;labelPadding=0 4;`, with `exitX`... and
  `entryX`... inserted before those two when an end is on a connection point. Released
  on the outline between points, the end gets a point on the outline
  (`entryX=0.625;entryY=1;...;entryPerimeter=0`). Released on a shape that is not
  connectable, or on an edge, the end is a free point. An edge from a shape back to
  itself gets `innerLoopWaypoints=1`. A new edge goes under the nearest common ancestor
  of its ends.
- **Dragging an edge by its body** frees both ends at points, where it was connected.
- **An edge end released over two overlapping shapes** connects to the front one.
- **Waypoints**: dragging a straight edge's middle adds one; double-clicking one removes
  it, and so does dragging it onto the line between its neighbours (draw.io leaves an
  empty `<Array as="points"/>`); 3 units off that line is near enough. A waypoint less
  than 2 units from the line through a terminal's centre snaps onto it (1 snaps, 2 does
  not). Adding a waypoint to an edge, or reconnecting an orthogonal edge,
  also writes the label's relative position (`x="-0.1459"`) so that the label stays
  where it was drawn.
- **Orthogonal segment handles** write the whole route as waypoints; made level with
  the next segment, the two points coincide and stay.
- **Double-clicking an elbow edge's handle** turns the elbow vertical (`elbow=vertical`)
  and keeps the waypoint.
- **Edge labels** dragged by their handle write the relative position along the edge
  (`x`), the distance from it (`y`) and an empty `offset` point; a label that is a child
  cell writes its `offset`.
- **Delete** on a shape removes it and frees its edges' ends at the outline;
  **Ctrl+Delete** removes the edges too. Backspace is Delete.
- **Ctrl+D** duplicates 10 units down and right; **Ctrl+G** groups with
  `style="group"`, `connectable="0"` and the members' bounds.

## What no case does, and why

- Clicking a hover arrow (draw.io adds a connected copy): with the pointer resting as
  the driver lets it, draw.io did nothing on the click, so there is no result to judge.
- Clipboard, text editing, the wheel and touch: the event format has no events for
  them yet (12-evals, "What this cannot detect").
- Copy and paste by keys: draw.io's clipboard goes through the system clipboard.

`.no-viewer-parity` keeps these files out of the render-parity tiers: they are
interaction inputs, and many differ from one another by one attribute.
