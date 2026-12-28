# 05 Rendering and text

Status: draft

Covers D2, D6, D9. This is the highest-risk area of the project.

## Scene building

`scene` turns a page into a display list in this order: resolve style, build shape
geometry, route edges, lay out labels, emit primitives in z-order. Output is
deterministic: the same document produces the same display list on every machine.

## Shapes

- **Built-in shapes**: Rust functions from (bounds, style) to paths, ported from the
  upstream shape code.
- **Stencils**: an interpreter for draw.io's stencil XML (path commands, fill and stroke
  state, connection points, aspect handling). Stencil files are loaded at runtime from an
  installed pack; none are compiled into the Apache-licensed binary (01-licensing R3).
- **Images**: PNG, JPEG, SVG (via a Rust SVG renderer), data URIs.

## Edge routing

Ported from upstream (01-licensing R2), not reimplemented from observation, since parity
depends on reproducing its exact choices. Includes perimeter intersection per shape,
connection point constraints, orthogonal routing, loop edges, parallel edge handling,
arc and curve rounding, line jumps.

Painting an edge is ported the same way (`crates/scene/src/edge.rs` and the `marker`,
`curve`, `jumps`, `arrow` and `along` modules of `crates/routing`):

- The connector draws its line through the route without points that coincide with
  their predecessor, shortened at each end by its arrowhead. `curved=1` joins
  quadratic curves at the midpoints between the inner points; `bezier=1` reads the
  points as cubic control points when their number fits.
- An edge with `jumpStyle` hops over the non-curved edges painted before it (`noJump`,
  `jumpLayers` and `jumpSize` apply). Curved edges take no part.
- `flexArrow`, `link` and `arrowConnector` are outlines around the route; `arrow` is a
  fixed block arrow between the ends; `filledEdge`, `pipe` and `wire` paint the
  connector twice. An edge shape draw.io does not know is a connector.
- Bounding boxes: the box of the route points grown by the marker allowance, except
  for curved connectors and the outlined shapes, which take the box of what was
  painted, with coordinates rounded to two decimals as in draw.io's SVG.
- The label is anchored at the point of the edge geometry: `x` along the route (the
  distance rounded to whole units), `y` across it, plus the offset. Cells whose parent
  is an edge take that point as their origin. `curveGeometry=1` measures along the
  painted curve. A plain-text label is placed as an SVG text element is, with its
  background on the text box snapped to whole pixels.
- An edge that ends on another edge ends at the middle of that edge's route.

## Text

No browser layout engine is used. The `text` crate owns:

1. **Font loading**: fonts are loaded by the application and shipped with it. A default
   set covers the families draw.io offers by default with metric-compatible open fonts.
   System fonts are not accessible from WASM, so a diagram using an unavailable font falls
   back and is flagged.
2. **Shaping**: a Rust shaping library; bidirectional text and complex scripts supported.
3. **Layout**: line breaking, wrapping to shape width, alignment, vertical alignment,
   overflow modes (visible, hidden, fill, width), spacing keys.
4. **HTML subset**: a parser and layout for the constructs draw.io labels actually
   contain. Initial subset:
   - Inline: `b`, `strong`, `i`, `em`, `u`, `s`, `strike`, `sub`, `sup`, `font` (face,
     size, color), `span` with inline `style`, `a`, `br`, `code`.
   - Block: `div`, `p`, `h1` to `h6`, `ul`, `ol`, `li`, `blockquote`, `pre`, `hr`.
   - Tables: `table`, `tr`, `td`, `th` with borders, padding, colspan, rowspan.
   - `img` with explicit size.
   - CSS properties, inline only: color, background-color, font-family, font-size,
     font-weight, font-style, text-decoration, text-align, line-height, margin, padding,
     border, width, height, vertical-align, white-space.
   - Anything else: content is kept, the unsupported construct is ignored, and the cell
     is flagged in the parity report.
5. **Editing** (M2 onward): caret, selection, IME composition, clipboard, undo, for both
   plain and rich labels.

### Text parity

draw.io lays out HTML labels with the browser, so its output varies by browser, OS and
installed fonts. Exact glyph-level parity with every environment is not achievable.
Policy:

- The reference environment is fixed (11-testing-and-parity) with a fixed font set.
- Line breaks and label bounding boxes must match the reference; glyph anti-aliasing
  differences are tolerated by the diff.
- Text mismatches are reported separately from geometry mismatches.

### HTML labels: what the reference browser does

draw.io draws an `html=1` label as a `foreignObject` holding a flex container, an item
and an inline-block box with the markup; Chromium lays it out. `crates/text` (modules
`html`, `css`, `style`, `layout`, `inline`, `table`, `paint`, `rich`) does the same
without a browser and `crates/scene/src/label.rs` ports the placement
(`mxSvgCanvas2D.createCss`, `mxText`, `mxCellRenderer.getLabelBounds`). Everything below
was measured in the reference container (DOM rectangles from a probe page, pixels from
reference renders), not taken from memory of the engine. Unit tests in
`crates/text/src/chromium_cases.rs` hold a set of the measured word boxes.

What labels contain (DC2). Across the `html=1` labels of the feature, real and external
tiers (896 labels): `font` in 120, `b` 102, `br` 70, `i` 33, `span` 24, `div` 11, `sub`
4, `li`, `u`, `h1`, `p` 3 each, `ul` 2, inline `svg` 2 (one file), `strike`, `hr`, `ol`
and one table. Inline CSS is mostly `font-size` (114) and `color` (63), then
`font-weight`, `border-color`, margins, `text-align`, `font-family`, `font-style`,
`background-color`, `line-height`, `letter-spacing`. Everything in that list is laid
out except inline `svg`, which is left out with a note.

Layout:

- Lengths sit on a 1/64 px grid. Text run widths round up to it; margins, paddings and
  percentages truncate to it. Font ascent and descent round to whole pixels; a
  `line-height` of 1.2 is floored to the grid and the half-leading is floored.
- A wrapping label is as wide as the cell (less spacing). A non-wrapping label sits in a
  flex container one pixel wide, so its content is laid out at its minimum content
  width: tables there use their column minimums and `td width` has no effect.
- A flex item with `overflow: hidden` has minimum width 0, so a clipped label shrinks to
  the container; any other label keeps at least its minimum content width.
- Between two printable ASCII characters Chromium uses a break table of its own, not
  UAX #14: a break after `-` unless a digit or one of `!$),./:;?]}` follows, after `?`
  unless one of `!"'),./:;?]}` follows, and after other punctuation only before an
  opening `(<[{`. A URL therefore stays whole up to a hyphen or `?`. All 8836 pairs
  were measured. Other text uses UAX #14 (`unicode-linebreak`).
- `text-indent` shifts the first line and takes its amount off the width that line is
  centred or right-aligned in.
- Tables (automatic layout). A cell is content plus padding (1px, or `cellpadding`) plus
  border (1px inset when the table has `border`); `width` and `height` on a cell are
  content sizes. Columns: when the table is narrower than its maximum, each column gets
  `min + (max - min) * (avail - sum min) / (sum max - sum min)`; when wider, automatic
  columns share the excess in proportion to their maximum widths. Widths are floored to
  the grid and the last column takes the remainder. A percentage column takes its share
  of the table width less the spacing. A cell spanning columns widens them by what it
  lacks; a cell spanning rows does the same for row heights. A table of `height: 100%`
  shares extra height between rows. Captions are blocks above the grid; `thead`, `tbody`
  and `tfoot` order the rows; an empty row has height 0 but keeps its spacing.
- Collapsed borders: on every grid edge the wider border wins. A cell is laid out with
  half of each surrounding edge as its border; the table's own extent adds half of the
  widest edge along each outer side.

Painting:

- Upright text (rotation a multiple of 90 degrees, including `horizontal=0`) is drawn
  with FreeType's light autohinter (vertical hinting only), the baseline at
  `floor(y + 0.5)` and the pen position rounded to a quarter pixel. `skrifa`'s
  autohinter with the light target reproduces it. Text at other angles is unhinted, with
  the baseline still rounded in the label's own space.
- Decorations: thickness `max(1, size / 10)` of the decorating box's font, painted as
  `floor` of that, at least 1. Underline top is
  `floor(baseline + max(1, ceil(thickness / 2)) + 0.5)`; line-through top is
  `floor(baseline - A + 2A / 3 - thickness / 2 + 0.5)` with `A` the rounded ascent.
- Backgrounds and borders snap to whole pixels, each edge by `floor(v + 0.5)`.
- List markers: the bullet is a box of `floor((floor(2A / 3) + 1) / 2)` pixels,
  `floor(2A / 3) + 7` left of the content edge and
  `floor(3 * (A - floor(2A / 3)) / 2)` below the line top; `circle` is a 1px ring.
  Numbers are right-aligned at the content edge with a following space.
- Inset and outset borders: with `v` the largest channel over 255, the lit side is the
  colour times `min(1, v + 0.33) / v` and the shadowed side times `max(0, v - 0.33) / v`;
  colours as dark as `#202020` or darker are lightened once for the shadow and twice for
  the light. Black comes out as `#545454` and `#a8a8a8`.

Fonts: Helvetica, Arial and generic sans map to Liberation Sans; Times and serif to
Liberation Serif; Courier and Courier New to Liberation Mono; unknown families fall back
to Liberation Serif, as in the reference container. Every substitution of a family that
is not one of these is reported as a note.

The families an Excalidraw scene names are bundled and resolve to themselves, in any
letter case, wherever a family list is read (the `fontFamily` style, `font-family`
and `<font face>` in a label): `Excalifont`, `Virgil`, `Cascadia` or `Cascadia Code`,
`Nunito`, `Lilita One`, `Comic Shanns`, `Assistant`. No note is reported for them.
The reference container has none of these fonts and would draw them with Liberation
Serif, so there is no reference picture to match: line metrics and advances are the
fonts' own, taken the same way as for Liberation (ascent and descent rounded to whole
pixels). A document that names none of these families is laid out and drawn exactly as
before.

- Faces: Nunito and Assistant have a regular and a bold face; the others have one face.
  A bold or italic request a family cannot meet is drawn with the nearest face it has
  (the regular one, or the bold one for bold italic). Nothing is synthesised, where a
  browser would smear or slant the regular face.
- Nunito is one variable file; regular is its weight 400 and bold its weight 700.
- Excalifont and Virgil are kept as WOFF2 and decompressed when a label first uses
  them, once per process. All fonts are compiled into the native binary and into each
  WebAssembly module, the same in the command line, the exports, the editor and the
  viewer. Text is drawn as outlines everywhere, so an exported SVG or PNG neither
  embeds nor refers to a font file. Only the twelve Liberation faces are parsed when a
  font set is made; the others are parsed when text first asks for them.
- Cost (2026-12-28): 1,205,284 bytes of font files. The editor module grew from
  23,665,703 to 25,172,683 bytes (7,848,773 to 8,531,366 gzipped) and the viewer module
  from 9,021,161 to 10,531,134 (3,874,437 to 4,560,416 gzipped), fonts and
  decompressor together.

Not matched. The monospace substitution, clipping, images, floats and the other
unsupported CSS are reported as notes on the cell; the border and opacity differences
are not:

- Generic `monospace`, `code`, `pre` and `tt` resolve to Tlwg Typo in the reference
  container. That font is not bundled (its licence is GPL-family), so such text is drawn
  with Liberation Mono at Tlwg Typo's advance and line metrics: positions match, glyph
  shapes are visibly heavier.
- Dashed and dotted borders: Chromium fits the gaps so that both ends of a side carry a
  dash; ours start at one end with a fixed period, so dashes are off by up to a period.
- Borders in the element's own colour with no colour stated (the default `hr`,
  `border: 4px outset`) came out `#9a9a9a` and `#eeeeee` for both black and grey text.
  That is reproduced for grey colours only; the rule behind it was not found.
- Overflow clipping (`overflow=hidden`, `width`, `block`) drops whole glyphs that fall
  outside the clip instead of cutting them, since the display list has no clip.
- `textOpacity` is applied to each painted piece, not to the label as a group, so
  overlapping pieces (text on a label background) are slightly darker than upstream.
- Images in labels are drawn as a placeholder box of the right size: data URIs are
  measured but not decoded, external URLs are not fetched.
- Floats, positioning, `border-radius`, shadows, background images, `line-height:
  normal` on fonts other than the three bundled families, bidirectional text and
  vertical writing modes are not handled; content stays in normal flow.
- Collapsed table borders are painted as solid rules in the winning colour; inset and
  outset shading on collapsed edges was not measured.

## Effects

Shadows, gradients (linear, radial), glass, opacity, dashed patterns, sketch (rough)
style with a seeded generator so renders are stable across clients.

### Paint

What the reference does, from its source at the pinned commit and from measured
renders, and what `crates/scene/src/paint.rs`, `crates/shapes/src/rounding.rs` and
`crates/render` do to match. The sketch style has its own part below.

- Colours (`crates/style/src/css.rs`): `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
  `rgb()`, `rgba()`, `hsl()`, `hsla()`, the 148 CSS names, `transparent`, all without
  regard to case; `light-dark(a, b)` is `a`. `default` and `inherit` are the
  defaults (white fill, black stroke). A value that is not a colour (hex without
  `#` included) gives a black fill and no stroke.
- Stroke width: the style value rounded to two decimals and at least 0.1, so
  `strokeWidth=0` is a faint line, not none. Dash patterns are multiplied by the
  style's stroke width as written (by 1 with `fixDash=1`) and rounded to two
  decimals; the default pattern is `3 3`.
- `linecap`, `linejoin`, `miterlimit` apply to outlines the reference draws as
  `path` elements: lines and every shape except the plain rectangle and the ellipse
  (`rect` and `ellipse` elements, which keep mitred joins and butt caps).
- Opacity: fill alpha is `opacity * fillOpacity`, stroke alpha `opacity *
  strokeOpacity`, each applied to its own paint, so a translucent stroke shows the
  fill under its inner half.
- Gradient (`gradientColor`, `gradientDirection` north, south, east, west, radial):
  from `fillColor` to `gradientColor` across the bounding box of the painted outline,
  taken before flips and rotation, so the gradient turns with the shape. Radial runs
  from the centre to the ellipse inscribed in that box. Both stops carry the fill
  alpha. `Item::gradient` holds the two colours and the map from the unit square to
  the page. The PNG backend computes each pixel's colour from its place on the page
  in double precision, so a tile and the whole image agree; the SVG backend writes a
  `userSpaceOnUse` gradient with that map as `gradientTransform`.
- Shadow (`shadow=1`; `shadowOffsetX` 2, `shadowOffsetY` 3, `shadowBlur` 2,
  `shadowColor` black, `shadowOpacity` 25): the reference puts CSS `drop-shadow` on
  the group of everything the cell paints except its label, so the shadow is the
  blurred coverage of fill and stroke together, including a translucent or unfilled
  shape's, and is not turned with the shape. The browser takes the blur length as the
  standard deviation; from 2 pixels up it blurs with three box passes of the width
  the filter specification gives, below that with a Gaussian. `Item::shadow` is set
  on every item of the cell; consecutive items of one element with the same shadow
  cast it together. The cell's bounding box grows by twice the blur on every side
  and by the offset, rounded up, on the side the shadow falls to, before the stroke
  and the rotation are added, whether or not anything is painted. The SVG backend
  writes a group with an `feDropShadow` filter.
- Rounded polygons (`rounded=1` on rhombus, triangle, hexagon, parallelogram): each
  corner is cut back by `arcSize / 2` (default 20, so 10), at most half the side, and
  joined with a quadratic curve through the corner (`mxShape.addPoints`). Cylinder
  has no rounded form.
- Glass (`glass=1` on a filled rectangle, rounded rectangle, ellipse or rhombus): a
  white gradient from 90% to 10% alpha over the upper part of the shape, drawn on top
  (`paintGlassEffect`).
- Ellipses and the corners of rounded rectangles are conic sections cut into the
  quadratic pieces the reference rasteriser cuts them into, starting where an SVG
  `ellipse` or `rect` starts; where a dashed outline's dashes fall depends on it.
  That is how the reference fills them and draws them as hairlines. A wider,
  undashed stroke follows the arcs themselves, drawn as four cubic arcs
  (`Item::stroke_path`, `Path::stroke_outline`); dashes are measured along the
  coarse form. List markers in labels are drawn with the cubic arcs they were
  measured with (`Path::ellipse_arcs`).
- Thin strokes: the reference rasteriser draws a stroke of at most one pixel as a
  hairline, measuring the width through the shape's rotation (longer component plus
  half the shorter), so a 1 pixel stroke on a turned shape is a real stroke
  (`Stroke::hairline_factor`).

Not matched: the outline of turned shapes and thick slanted or curved strokes still
differs from the reference along the edge by a fraction of a pixel's coverage. The
reference rasteriser snaps edges to a sub-pixel grid and computes coverage
analytically; `tiny-skia` supersamples. Every pixel is within the edge tolerance,
but the differences along one long edge share a sign, which the strict diff's
imbalance rule fails. An exact area-coverage rasteriser was tried and scored worse
(unit 141 against 142, judging tier 192 against 198), because the reference is not
exact either. Closing this needs the reference's own scan converter.

### Sketch

`sketch=1` draws a cell with a hand-drawn generator. The target is draw.io's own
sketch output for the same file (07, EX1). What follows was read from draw.io's
source at the pinned commit (`js/diagramly/Editor.js`, `js/grapheditor/Shapes.js`,
`js/export.js`) and from the bundled generator (`js/rough/rough.min.js`, rough.js
4.6), and checked number by number against the paths in draw.io's own SVG for the
pages listed under "Checked".

Where it lives: `crates/rough` (`diagrove-rough`) is a line-by-line port of the
generator with no dependencies; `crates/scene/src/sketch.rs` is draw.io's rough canvas,
which decides what the generator is asked; `crates/shapes` tells it how each part of a
shape was painted (`Part::prim`, `Part::local`).

- **When.** `sketch` set to anything but a zero, on shapes and edges. `sketchStyle`
  is `rough` unless it says `comic`.
- **Seed.** From the cell's ID: `seed = 1`, then for each UTF-16 unit of the ID
  `seed = ((seed << 5) - seed + unit)` in 32 bits. Every canvas call of the cell
  starts the sequence again from that seed. The generator's numbers are
  `seed = imul(48271, seed)`, taken as `(seed & 0x7fffffff) / 2^31`. A seed of 0 makes
  the original fall back to `Math.random`; Diagrove uses a fixed seed there instead, so
  such a cell (an ID that hashes to 0) is stable but not draw.io's.
- **Options** and their defaults: `jiggle` is the roughness (1), `curveFitting`
  (0.95), `bowing` (1), `hachureAngle` (-41), `hachureGap` (-1: four stroke widths),
  `dashGap`, `dashOffset` and `zigzagOffset` (default to `hachureGap`), `fillWeight`
  (-1: half the stroke width), `simplification`, `disableMultiStroke`,
  `disableMultiStrokeFill`; `preserveVertices` is always on. A value that is not a
  number (`auto`) is the default. The editor's own defaults for new sketch shapes
  (`jiggle=2`, `curveFitting=1`) are written into the style by the editor and are not
  defaults of the renderer.
- **Fill style.** `fillStyle` is one of `hachure`, `solid`, `zigzag`, `cross-hatch`,
  `dashed`, `zigzag-line`. `auto`, no value and `dots` (switched off upstream) pick
  by the fill: solid when the cell has a gradient or its fill colour is the default
  or the text `#ffffff` (compared as text: `#fff` and `white` are hatched), hachure
  otherwise. Very large fills are thinned or made solid (`limitFill`: more than
  200,000 for width plus height, or more than 100,000 lines).
- **What is roughened.** Every canvas call of the shape or edge painter: `rect` and
  `ellipse` go to the generator's rectangle and ellipse; `roundrect` and every path
  go to its path function (a rounded rectangle as lines and quadratic corners, an
  arc as the cubic curves of `arcToCurves`). Coordinates are handed over with two
  decimals and the generator's output is written with two decimals. That covers
  shape outlines and inner lines, table and swimlane lines, edge lines, every pass
  of `filledEdge`, `pipe` and `wire`, `flexArrow`, `link` and `arrow`, and markers
  (a marker is a path, an oval marker an ellipse). A solid fill is a filled path; a
  hatch is stroked in the fill colour at the fill opacity, undashed, as wide as
  `fillWeight`; the outline is stroked with the cell's stroke, dashes included.
  Fills come before the outline. Line caps and joins are round unless the style
  names them. Opacity, rotation, flips and `direction` apply as for clean cells.
- **What stays clean.** Labels, images, the glass highlight, shadows' own blur (the
  shadow follows the rough paths), the placeholder of an unknown shape, and
  everything of a cell without `sketch=1`.
- **Generator input and the page origin.** The rough canvas hands the generator the
  coordinates the painter passes, less the view translate. A painter that draws at
  page positions (rectangle, ellipse, rhombus, process, edges, markers, table lines)
  therefore gives diagram coordinates whatever the translate. A painter that first
  moves the canvas to the cell's corner (`mxActor`, `mxCylinder`, `mxSwimlane` and
  the Shapes.js painters that call `c.translate(x, y)`) passes coordinates from that
  corner, so the generator sees corner coordinates less the view translate. The
  hatch fills round to whole units in turned coordinates, so for those shapes the
  ends of the hatch lines move with the translate. The export page draws the diagram
  once untranslated, measures it, and draws it again translated by the floored
  origin of its bounds; `diagrove_scene::build_for_export` does the same two passes
  when a page has a sketched cell (`sketch::view_shift`). `diagrove render` and the
  parity measure use it. `diagrove_scene::build`, which the editor, the viewer, the
  export dialog's formats and the agent image API use, applies no translate, as
  draw.io's editor does at its default view: a cell's drawing then depends on that
  cell alone, which the editor's partial rebuilds need. The two differ only in
  where hatch lines of corner painters end, by less than a pixel. Which painter is which is
  `ShapeKind::paints_from_corner`, checked for every shape kind against draw.io's
  output. Outlines do not depend on the translate.
- **Quirks kept.** (1) A `rect` or `ellipse` call that only strokes, on a cell with
  a fill colour, still has its fill generated; a solid fill's outline is then
  stroked as an extra line (seen on `endState`, `doubleEllipse`), a hatch is
  dropped. (2) The rough canvas builds a path without the canvas translate, so the
  three lines of a `datastore`, which the painter separates by moving the canvas,
  are drawn in one place. (3) After an arc the rough canvas leaves the pen exactly
  on the arc's end, where the plain canvas leaves it on the computed end; a
  following quarter arc is one curve, not two (`cylinder3`).
- **Bounds.** A sketched cell's bounding box also holds what was painted
  (`mxShape.updateBoundingBox` in Shapes.js adds the SVG box of the node: each
  piece's own box through the cell's transform, grown by half the stroke width), so
  the exported image is a little larger than for the clean cell and its size
  depends on the seed.
- **Stability.** No clock, no global state, no hash maps on the path: the same file
  gives the same display list on every run and machine. Native and wasm share the
  code; their `sin`, `cos` and `atan` may differ in the last bit, which the two
  decimals written hide except on an exact rounding tie.

Not drawn, each with a note or documented here:

- `sketchStyle=comic` (the older `HandJiggle` look) draws with unseeded
  `Math.random` upstream, so there is no output to match. The cell is drawn clean
  with the note "sketchStyle=comic is not rendered; drew clean lines".
- The dots fill: upstream turns `fillStyle=dots` into `auto`; so does Diagrove.
- Scale: the generator runs at scale 1 and the result is scaled. draw.io at another
  export scale feeds scaled coordinates to the generator, which gives a drawing that
  is less rough for its size. Parity is measured at scale 1.
- Square caps on a sketched partial rectangle's lines (upstream sets them after the
  rough canvas set round ones); Diagrove draws them round. Half a pixel at line ends.
- Thick (2 px and more) and turned rough strokes share the rasteriser limit under
  "Paint" above: the geometry is draw.io's, the coverage along the edge is not, so
  such pages pass the tolerant diff and fail the strict one.

Checked. `crates/rough/src/tests.rs` compares the port with the real rough.js on 34
cases (every fill style, options, degenerate input). `corpus/unit/sketch-*.drawio`
are 18 self-authored pages with draw.io references: every shape kind, fill styles
and options, generator options, paint, rounded shapes, containers and tables, edges,
markers, edge shapes, transforms, and a scene imported from Excalidraw. 15 pass the
strict diff and all 18 the tolerant one; `sketch-thick-strokes`, `sketch-edge-shapes`
and `sketch-transforms` hold the thick and turned strokes and are in
`eval/known-failures.tsv`. For all 77 single-shape probes (every shape kind) the path
numbers equal draw.io's SVG to the two decimals written.

## Backends

- CPU raster (PNG) and SVG first; these serve the CLI and parity runner.
- Interactive canvas (decided 2026-12-16; 02-architecture, "Canvas drawing"): tiles from
  the CPU rasteriser composited through wgpu, with a low-resolution overview as
  level-of-detail. No tessellated paths or glyph atlas. Measured: 60 fps pan and zoom up
  to 5,000 cells, with the picture soft during a zoom and frames of up to 125 ms while
  it sharpens at 5,000 cells. 10,000 elements were not measured.

## Image export

`crates/export` (`diagrove-export`) writes PNG and SVG files of a document with the
options of draw.io's export dialogs (`EditorUi.exportImage`, `exportSvg`, the actions
`exportPng` and `exportSvg` in `Menus.js`) and of its command line (`js/export.js`),
ported at the pinned commit. `diagrove export` is the command line; the editor's
Export menu will call the same API (M2-13, UI not built). WASM-compatible.

API: `png(document, page, fonts, options)`, `svg(...)`, `diagram_copy(...)` (the XML
an editable image carries) and `file_properties(document)` (scale and border recorded
in an image's copy, which draw.io reuses when it saves the image again).

| Option (`Options`) | draw.io | Default |
|---|---|---|
| `scale` | Zoom | 1 |
| `border` | Border width | 0 |
| `transparent` | Transparent background; otherwise the page background, white when the page has none | off |
| `shadow` | Shadow (`drop-shadow(3px 3px 1.7px)` in `#3D4574` at 40%) | the page's `shadow` |
| `grid` | Grid (`#e6e6e6`, minor lines at 20%, a major line every 4) | off |
| `embed` | Include a copy of my diagram: all pages or the current page, `tEXt` or `zTXt` | none |
| `selection` | Selection Only: the cells and everything below them | none |
| `crop` | Crop (with a selection: to the selection, otherwise the diagram's size) | on |
| `all_pages` | SVG: all pages, one image with an SVG view per page | off |
| `dpi` | DPI (PNG `pHYs` chunk) | none |
| `frame` | Which path sizes the image: `Dialog` or `Cli` | `Dialog` |

### Frames

Both paths crop to draw.io's graph bounds (the scene builder's `graph_bounds`, or the
union of the selected cells' bounding boxes, shape and label) and translate by whole
units so strokes stay crisp; they differ in the details.

- **Dialog** (`Graph.getSvg`, `Editor.exportToCanvas`). The bounds grow by the
  half-pixel offset of every painted cell drawn with an odd stroke width
  (`mxImageExport.getSvgShapeOffset`; recorded per cell in `Scene::cells`). Size
  `max(1, ceil(width) + 2 * border)`, plus 5 for a shadow without border, plus 6 for
  the shadow (`addSvgShadow`). Page point `p` is drawn at `p + floor(border - x)`. A
  PNG is that SVG drawn on a canvas at the scale: `ceil(size * scale)` pixels, so the
  border is scaled too. An SVG is drawn at the scale directly: `ceil(width * scale) +
  2 * border` (+6 for a shadow), with `p * scale + floor(border - x * scale)`.
- **Cli** (`js/export.js`, draw.io's desktop command line and export server). PNG:
  the view is scaled and moved by `floor(border - floor(x))`, and the image is
  `ceil(ceil(width * scale + border * scale) + 1 + (x + tx) * scale)` wide. At scale 1
  with no border, transparent, this is `diagrove render` byte for byte (test
  `cli_frame_equals_render_at_default_options`), which is how the parity references
  are made. The shadow does not grow the image. SVG is the dialog's.

`diagrove export` uses `Cli` by default (`--frame dialog` for the other).

### Pictures

- PNG: background fill, then the grid (tiles starting at the diagram's origin, lines
  one unit wide scaled with the picture, as `exportToCanvas` draws its grid image),
  then the shadow (the drawing's coverage moved by 3, Gaussian blur of standard
  deviation 0.85, both times the scale), then the drawing.
- SVG: root as `Graph.createSvgNode` (`width="Npx"`, `viewBox`, background style), a
  background `<rect>`, the grid as a `<pattern>` as `getSvg` writes it, the drawing as
  outlines in a group with the shadow filter. With `all_pages`, the pages are nested
  `<svg class="gePageN">` stacked with 20 units between them, each preceded by its
  `<view>` elements (cleaned page name, cleaned page ID, `page-N`), with
  `createSvgWithViews`' style rules; the exported page shows by default. A page with
  nothing drawn is a 1 x 1 image, as draw.io's empty bounds give.
- The copy: see 04-drawio-compat, "Editable images", for the format and
  `diagram_copy` for which XML: all pages or the exported one, every page
  uncompressed, `<mxfile>` without `userAgent`, `modified`, `version`, `editor`,
  `type`, `etag`, with `host` (default `diagrove`), `pages` when more than one, `scale`
  and `border`; with a selection, draw.io's Selection Only copy (`encodeCells` of the
  topmost selected cells, which is the clipboard encoder, edge ends taken from the
  router) with the page's model attributes, on a page named `Page-1` with a
  generated ID (derived from the content, so exports are reproducible).

### Not matched

- Text: draw.io's SVG keeps labels as HTML in `foreignObject` with a text fallback;
  Diagrove writes outlines, so the SVG has no selectable text and no fallback. Links,
  tooltips and cell metadata (`data-*`, Embed Images, Embed Fonts, Tags and Layers,
  Optimize, the light and dark theme, `light-dark()` colours) are not written.
- The scale's own stroke parity: draw.io's SVG at a scale other than 1 takes the
  half-pixel offset from the stroke width at that scale; Diagrove's display list has
  the offsets of scale 1.
- Shadow and grid were written from upstream's code and checked by tests, not
  compared pixel for pixel with draw.io's output.
- Image size with `Frame::Dialog`: 34 of 38 checked files give draw.io's dialog PNG
  size exactly. The other four differ by 1 to 11 pixels on one side, where the
  renderer does not yet draw what draw.io draws (cell shadows in
  `shadow-and-gradient`; shapes and labels of three real-tier files that also fail
  parity), so the bounds differ.
- `Size: Page` (crop to the page format), width and height fields, JPEG and WebP,
  PDF, `getMaxCanvasScale` (draw.io shrinks huge canvases; Diagrove refuses images
  over 16,384 pixels a side).

### Checked

Unit tests (frames, blur, grid distance, view IDs, escaping); integration and property
tests in `crates/export/tests/export.rs`. Against real draw.io, with
`scripts/export-check/check.sh` (the reference container's pinned draw.io, its own
functions, no edits to `scripts/reference`): editable images written by Diagrove open
in draw.io as the expected diagram, editable PNG and SVG written by draw.io's export
dialogs and its export server open in Diagrove as the source, and the size of
draw.io's dialog PNG is compared with `--frame dialog`. Results are in the tracker's
change log.

## Open questions

- RT1: Shaping, font parsing and rasterisation libraries; confirm licences and WASM size.
- RT2: Which open fonts stand in for Helvetica, Arial, Times, Courier, Verdana and the
  rest, and whether their metrics are close enough for line-break parity.
- RT3: Whether to port upstream's own SVG text fallback (used when `html=0`) first, since
  it avoids HTML layout entirely and covers plain labels.
- RT4: Accessibility of a canvas-only editor (screen reader tree, keyboard navigation).
  Finding, 2026-12-16: egui builds an AccessKit tree, but AccessKit (0.25) has no web
  adapter and eframe does not publish the tree on the web; no candidate toolkit does.
  The way open to us is a hidden DOM mirror of the tree with ARIA roles, kept in step by
  the app. Not built (M2-14).
- RT5: answered 2026-12-16 for matching: yes, and they do, because the canvas shows the
  CPU rasteriser's pixels. Measured at 100% zoom, device pixel ratio 1, on all 18 pages
  of `corpus/real`, a screenshot of the rendered frame against `diagrove render` under the
  strict diff, on WebGPU and on WebGL2: 18 of 18 pass; 17 pages have no differing pixel;
  one (`uml-class-library`) has 296, all on the page-break guide line the editor draws
  under the diagram. Needs egui's dithering off and no sRGB conversion of the tile
  textures. Colour management beyond sRGB is still open.
