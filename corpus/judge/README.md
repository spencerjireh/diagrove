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
for f in containers shapes2 images edges2 paint; do cargo run --release -p diagrove-cli -- parity corpus/judge/$f --out parity-out/judge-$f; done
```
