# Judging tier

Files that features are scored on, written by a session that did not build those
features. They are authored from how draw.io behaves and how its editor saves files
(`html=1` labels, the editor's default styles), not from what Diagrove's renderer
happens to support. Hard cases are the point: if a file here is easy for the renderer,
that is a coincidence.

Rules:

- Whoever builds or fixes a feature does not add, edit or delete files in this tier,
  and does not tune the renderer against individual files here. A wrong reference is
  reported and fixed by someone who is not working on that feature.
- Every file is written from scratch with invented content. None is copied or adapted
  from `corpus/unit`, from a draw.io template or example, or from anyone else's
  diagram. Images inside labels are data URIs generated for this tier. No stencil,
  icon or template data (docs/specs/01-licensing.md, R3 and R4).
- The files are static. Each reference was rendered with
  `scripts/reference/render.sh` and looked at when it was added; a file draw.io
  rendered empty or wrongly was fixed or dropped before it was committed.
- Labels avoid the CSS generic families (`monospace`, `serif`, `sans-serif`) and tags
  that imply them (`<pre>`, `<code>`, `<kbd>`, `<tt>`), and scripts the bundled
  Liberation fonts do not cover. In the reference container those resolve to
  whatever other font is installed, so a reference would measure the container's
  font list, not draw.io.

## Folders

| Folder | Files | Pages | Judges |
|---|---|---|---|
| `labels/` | 148 | 149 | HTML labels: inline formatting, `<font>`, `<span>` CSS, line breaks and blocks, mixed sizes on a line, headings, sub/superscript, lists, tables, links, rules, images, entities and whitespace, wrapping, overflow modes, alignment, labels on edges, default sizes |
| `shapes/` | 60 | 61 | Basic shapes (rectangle, ellipse, rhombus, triangle, hexagon, cylinder, parallelogram, trapezoid): fills and colour forms, gradients, stroke widths including wider than the shape, joins, dash patterns and how they scale, opacity, rotation, `direction`, flips, rounding with relative and absolute arc sizes, tiny, zero, huge and extreme-aspect sizes, negative and fractional positions, z-order, groups, layers and hidden cells, shadows, malformed style strings |
| `edges/` | 88 | 89 | Straight edges, floating terminals on every basic perimeter (sixteen directions per shape, rotated, flipped, tiny and thin targets), all arrowheads filled, unfilled, at the start, sized and on thick strokes, fixed terminals with offsets, out-of-range values, perimeter projection, rotated and flipped shapes; the edge styles orthogonal, elbow, entity-relation, segment, isometric, loop, side-to-side and top-to-bottom over nine relative placements each, with waypoints, port constraints, rounded and curved corners, jetty sizes; self-loops; zero-length edges, overlapping and touching terminals, missing terminals, edges ending on edges, edges in containers |
| `containers/` | 49 | 49 | Swimlanes (vertical and horizontal, `startSize` values, collapsed, nested, pools with lanes, children and edges crossing lanes, `swimlaneLine`, `swimlaneFillColor`, `swimlaneHead`, `swimlaneBody`, rounded, rotated, title alignment, stack lists); tables as the editor saves them (`table`, `tableRow`, `partialRectangle` cells, titles, merged cells with `rowspan` and `colspan`, `rowLines`, `columnLines`, fixed rows, cell styles, edges to rows); `partialRectangle` side flags; groups, nested, collapsed and rotated; `container=1` on plain shapes, children outside the parent's bounds, fractional and negative offsets, relative children |
| `shapes2/` | 80 | 80 | The general shape set past the basic eight, two files per shape (its size keys at several values and at extreme sizes; rotated, flipped, with `direction` and rounding): cloud, document, note, step, cube, process, callout, line, UML actor, lifeline, frame, internal storage, folder, data storage, card, tape, delay, display, manual input, off-page connector, or, xor, double ellipse, single and double arrow, cylinder variants, and further flowchart, UML and geometric shapes; floating terminals from sixteen directions on the step, lifeline, callout, backbone, center, orthogonal, parallelogram, hexagon, trapezoid and triangle perimeters |
| `images/` | 21 | 21 | Image cells with PNG, JPEG and SVG data URIs, aspect kept and stretched (`imageAspect`), `imageAlign`, `imageVerticalAlign`, label positions, `imageBorder` and `imageBackground`, rotated, flipped, opacity, transparency over other cells, scaling up and down, edges ending on images, shadows; the `label` shape with an image, its size and alignment keys |
| `edges2/` | 54 | 54 | Curved edges on every edge style with waypoints; the ER arrowheads at the start, both ends, sized, thick, at angles; `manyOptional` and the two Mermaid markers; every arrowhead at the start unfilled, sized and on thick strokes; edge label cells (positions along the edge, offsets, several per edge, backgrounds and borders, on curved and orthogonal edges, wrapping); `flexArrow`, `link` and `arrow` edge shapes with their width keys, `filledEdge`, `pipe`, `wire`; line jumps (`arc`, `gap`, `sharp`, `line`, `jumpSize`, drawing order); parallel edges; unknown edge style, shape, marker and jump names |
| `paint/` | 43 | 43 | Gradients in every direction including radial on twelve shapes, with opacity, rotation and flips; shadows on vertices and edges with opacity, no fill, rotation and the shadow colour, offset and blur keys; rounding on twenty polygon shapes with relative and absolute arc sizes; `glass=1`; dash patterns with stroke widths and `fixDash`; `fillOpacity` and `strokeOpacity`; colour forms (`default`, `none`, `inherit`, `light-dark(...)`, named colours, short and eight-digit hex, `rgb(...)`) |
| `sketch/` | 132 | 132 | draw.io's sketch style (`sketch=1`, drawn with its bundled rough.js): the basic shapes and twenty-two further shapes without fill, with the default fill, hatched, solid and as the editor's Sketch checkbox writes them; rounding; `fillStyle` (auto, hachure, solid, zigzag, cross-hatch, dots, dashed, zigzag-line, unknown names), `fillWeight`, `hachureGap`, `hachureAngle`, `dashOffset`, `dashGap`, `zigzagOffset`, gradients, opacity, colour forms; stroke widths, colours, dash patterns with and without `fixDash`, `jiggle`, `curveFitting`, `simplification`, `bowing`, `disableMultiStroke`, `disableMultiStrokeFill`, stroke `none`, values of the `sketch` key; the comic style; edges (straight, waypoints, orthogonal, curved, rounded, every arrowhead filled and unfilled, at the start, sized, dashed, thick, labels, edge shapes, self-loop, line jumps); rotation, flips, `direction`, tiny, large and extreme-aspect sizes, negative and fractional positions; sketch next to clean shapes, containers, swimlanes, pools, groups, tables, shadows, glass, opacity, labels, images; whether the roughness depends on id, position or order; what the Excalidraw import writes |
| `plain-labels/` | 103 | 103 | Labels without `html=1` (M1-36): swimlane titles (`startSize` values, `horizontal=0`, collapsed, pools, children, alignment, spacing, several rows, wrapping, fonts, rotated and flipped); shapes whose label area is not the whole box, with and without `boundedLbl=1` (cylinders, cube, note, folder, card, process, callout, document, tape, UML frame, triangle, actors, the `text` cell); `labelPosition` and `verticalLabelPosition` in every combination, with `align`, `verticalAlign`, spacing, several rows, wrapping, rotation and on those shapes; `align` and `verticalAlign` grids; `spacing` and each `spacing*` key, negative values; `labelWidth`; `whiteSpace=wrap` with long text, explicit line breaks, long words and runs of spaces; every `overflow` value; `rotation`, `horizontal=0`, `flipH`, `flipV`, `direction`; `labelBackgroundColor` and `labelBorderColor`; font style bits, sizes, colour, opacity and family; edge labels (position along the edge, offsets, alignment, backgrounds, several rows, wrapping, label cells); empty and whitespace-only labels, leading and trailing spaces and line breaks; text that would be markup in an HTML label; the same label plain and with `html=1` side by side |

`roundtrip/` is a different kind of judging file: 150 files an exporter is scored on,
measured by `diagrove roundtrip`, not by the viewer's parity run. It has its own
`README.md`, and `diagrove parity corpus/judge` skips it (`.no-viewer-parity`). So do
`edits/` (edit scripts with draw.io's results, `diagrove edits`) and `interact/`
(pointer and key scripts with draw.io's results, `diagrove interactions`), each with its
own `README.md`.

File names start with the construct they isolate (`inline-`, `font-`, `span-`, `br-`,
`div-`, `p-`, `mixed-`, `heading-`, `sub-sup-`, `list-`, `table-`, `link-`, `hr-`,
`img-`, `entities-`, `whitespace-`, `wrap-`, `overflow-`, `align-`, `label-`,
`edge-`); `combo-` files combine several.

In `edges/`, a `-placements` file holds the same edge between a source `S` and a target
`T` in nine relative positions: far right, right and below, directly below, left and
below, overlapping in x, overlapping in y, overlapping in both, right and slightly
above, and touching. A `floating-star-` file aims sixteen edges at one shape from all
around it.

In `shapes2/`, a `-keys-and-sizes` file holds one shape with each of its size keys at
several values, then the default shape very wide, very tall, tiny and at a fractional
size; a `-rotated-flipped` file holds it rotated, flipped, with `direction` and rounded.
A `perimeter-star-` file aims sixteen edges at one shape from all around it. In
`paint/`, an `-on-shapes` file applies one paint setting to the same twelve shapes.
The pictures in `images/` are drawn for this tier: a hill with a sun, a striped flag,
a tower, a small photo-like gradient and three SVG drawings.

Scaled raster images are smoothed by the browser that renders the reference, so the
`images/` files with a picture drawn larger or smaller than its pixel size measure
that smoothing as well.

In `sketch/`, the roughness of a cell is seeded from its id (draw.io hashes the id into
the seed it gives rough.js), so a file renders the same every time and every reference
was rendered twice and compared byte for byte. The `stable-` files hold the same four
shapes and one edge: with other ids (`stable-ids-`: a different drawing), moved
(`stable-position-`: the same drawing; a fractional shift moves the hatching, which
rough.js rounds to whole units), in another document order and inside a group (the same
drawing). `sketch/unstable/` holds three comic-style files draw.io renders differently
each time (it has its own `README.md` and `.no-viewer-parity`). The `import-` files are
what `diagrove from-excalidraw` wrote for the judge's own scenes in
`sketch/import-sources/`; the `fontFamily` key of the two text cells in
`import-angles-opacity-text` was removed, because the hand-drawn families the import
names (`Excalifont`, `Virgil`) are not installed in the reference container and the
reference would measure its fallback font.

In `plain-labels/`, no cell carries `html=1` except the right-hand cell of each `pair-`
file, which repeats the cell to its left with `html=1` (and `<br>` for the line break).
That is on purpose and is the one place this tier departs from the editor's default
styles: draw.io places a plain label by the same rules as an HTML one (label area of
the shape, label position, alignment, spacing) but draws it differently, and files
written by other tools usually have no `html=1`. File names start with what they
isolate: `swimlane-`, `shape-`, `position-`, `align-`, `spacing-`, `labelwidth-`,
`wrap-`, `overflow-`, `rotation-`, `flip-`, `direction-`, `background-`, `font-`,
`edge-`, `empty-`, `markup-`, `pair-`. A `shape-` file holds one shape plain, with
`boundedLbl=1`, with the label at the top left and at the bottom right, and then with
its size keys changed. Every reference was rendered twice and the two renders compared
byte for byte; the folder's own `README.md` lists what draw.io does with plain labels
that is easy to get wrong.

Some files go past what Diagrove claims today (gradients, shadows, the less common
arrowheads and edge shapes, `direction`). They are here so the claim can grow without
the builder writing its own test.

## Measuring

```bash
cargo run --release -p diagrove-cli -- parity corpus/judge/labels --out parity-out/judge-labels
```

```bash
cargo run --release -p diagrove-cli -- parity corpus/judge/shapes --out parity-out/judge-shapes
```

```bash
cargo run --release -p diagrove-cli -- parity corpus/judge/edges --out parity-out/judge-edges
```

```bash
for f in containers shapes2 images edges2 paint sketch plain-labels; do cargo run --release -p diagrove-cli -- parity corpus/judge/$f --out parity-out/judge-$f; done
```
