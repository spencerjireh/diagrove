# 01 Licensing and reuse

Status: accepted (2026-12-14). This is an engineering policy, not legal advice. Get a
lawyer's read before a public release.

## What was checked

Source: `jgraph/drawio`, branch `dev`, commit `9d42d1cbb3b3043971f8fbebf5b2e932db154897`,
read on 2026-12-14.

| Item | Finding |
|---|---|
| Source code | Apache License 2.0 (`LICENSE`, README) |
| `NOTICE` file | None in the repository |
| Icon sets and stencil libraries | Separate terms (`src/main/webapp/stencils/LICENSE`, README): they and any derivatives may not be used in, distributed for use with, or incorporated into Atlassian products or Atlassian marketplace products without written permission |
| Derivatives of stencils | The restriction explicitly covers conversions to other formats, traced reproductions, substantially similar visuals, and AI-generated images made from them |
| Diagram output | Exempt: exported images and documents made by end users are not restricted |
| Diagram templates | The README groups them with icons and stencils; the quoted terms name only icons and stencils. Treated here as restricted |
| Third-party icons | Some are owned by third parties (vendor icon sets); draw.io states their licences permit its use, which does not automatically extend to us |
| Trademark | "draw.io" is a registered EU trademark; no use of the name or logos implying affiliation, none as a product, project or domain name |
| Contributions | Upstream accepts no pull requests |

## Consequences

1. **Porting code is permitted.** Apache-2.0 allows derivative works, including translations
   to Rust, provided the licence is included, modified files say they were modified, and
   existing notices are kept.
2. **Stencils are not open source.** The field-of-use restriction means stencil files, and
   anything converted from them, cannot be relicensed as Apache-2.0. They must not be
   committed to this repository or folded into Apache-licensed artifacts.
3. **The project name and branding must not use "draw.io".** Describing compatibility
   ("reads and writes the `.drawio` file format") is the limit.

## Rules

### R1 Our code

All original code is Apache-2.0. Every dependency must be Apache-2.0-compatible; no GPL
or AGPL. Enforced in CI with `cargo deny`.

Exception, decided on 2026-12-16: `imbl` and `imbl-sized-chunks` (MPL-2.0,
file-level copyleft) are allowed as unmodified dependencies of the CRDT library (Loro,
DM1). They must not be modified or vendored; if either is, its changed files have to be
published under MPL-2.0. BSL-1.0 (permissive) is added to the allow list for
`xxhash-rust`. Both remain items for a legal review.

### R2 Ported code

- Allowed sources: `src/main/webapp/js/**`, `src/main/webapp/mxgraph/**`,
  `src/main/webapp/shapes/**` (shape code, not stencil XML).
- Every ported file starts with a header:

  ```
  // Ported from jgraph/drawio <path> at <commit>.
  // Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
  // Modified: translated to Rust and adapted for Diagrove.
  ```

- Any copyright or licence header in the upstream file is carried over.
- Each port is added to the port ledger below.
- Bundled third-party libraries inside the draw.io repository are not covered by this
  rule. Check each one's own licence before porting from it.

### R3 Stencils, icons, templates

- Never committed to this repository in any form: not the XML, not converted or
  precompiled packs, not traced or redrawn copies, not AI-generated lookalikes.
- Fetched by a script at a pinned upstream commit into `vendor/drawio-assets/`
  (gitignored), with the upstream stencil `LICENSE` copied alongside.
- Any artifact that contains them (a compiled stencil pack, a Docker image) is published
  as a separate artifact from the Apache-licensed build, carries the upstream stencil
  terms, and is labelled as not Apache-2.0.
- The editor must work without them: a missing stencil renders as a labelled placeholder
  and the cell's data is preserved untouched.
- Vendor icon libraries (AWS, Azure, Cisco and similar) need their own licence check
  before any redistribution by us.

### R4 Parity corpus

- Reference renders of diagrams are diagram output and are exempt from the stencil terms.
- Corpus `.drawio` files must be ones we authored or ones whose licence allows
  redistribution. Do not commit upstream template files.

### R5 Naming and branding

- No "draw.io" or "drawio" in the project name, crate names published to a registry,
  domain or logo. Internal module names such as `compat_drawio` are fine.
- UI icons and visual design are our own (decision D15).
- The README and any site carry the non-affiliation statement.

## Port ledger

| Diagrove path | Upstream path | Upstream commit | Notes |
|---|---|---|---|
| `crates/routing/src/perimeter.rs` | `mxgraph/src/view/mxPerimeter.js`; `js/grapheditor/Shapes.js`; `mxgraph/src/util/mxUtils.js` | `9d42d1c` | Rectangle, ellipse, rhombus, triangle, hexagon, parallelogram, trapezoid, step, orthogonal, lifeline, backbone, callout and centre perimeters, with `direction`, `size`, `fixedSize` and the callout values |
| `crates/routing/src/marker.rs` | `mxgraph/src/shape/mxMarker.js`; `js/grapheditor/Shapes.js`; `shapes/er/mxER.js`; `shapes/mxSysML.js` | `9d42d1c` | Every registered arrowhead: the mxMarker set, dash, box, cross, circle, circlePlus, halfCircle, async, openAsync, the mermaid markers, the ER and SysML markers (marker code only, no stencils) |
| `crates/routing/src/edge_style.rs` | `mxgraph/src/view/mxEdgeStyle.js`; `js/grapheditor/Graph.js`, `Shapes.js`; `mxgraph/src/util/mxUtils.js` | `9d42d1c` | Orthogonal, segment, elbow, side-to-side, top-to-bottom, entity-relation, loop and isometric edge styles; port constraint masks |
| `crates/routing/src/view.rs` | `mxgraph/src/view/mxGraphView.js`, `mxGraph.js`; `js/grapheditor/Graph.js` | `9d42d1c` | Edge state update: fixed and floating terminal points, perimeter spacing, legacy anchor points. Scale 1 only; no ports |
| `crates/routing/src/curve.rs` | `mxgraph/src/shape/mxPolyline.js`; `js/grapheditor/Graph.js` | `9d42d1c` | Curved and bezier lines, the fine polyline along a curve |
| `crates/routing/src/along.rs` | `mxgraph/src/view/mxGraphView.js` | `9d42d1c` | Point of a relative geometry on an edge (`getPoint`) |
| `crates/routing/src/jumps.rs` | `js/grapheditor/Graph.js`; `mxgraph/src/util/mxUtils.js` | `9d42d1c` | Line jumps on straight edges: crossings and the painted line. Not ported: jumps on curves, the test budget and the bucket index |
| `crates/routing/src/arrow.rs` | `mxgraph/src/shape/mxArrowConnector.js`, `mxArrow.js`; `js/grapheditor/Shapes.js`; `mxgraph/src/util/mxUtils.js` | `9d42d1c` | Outline of flexArrow, link and arrowConnector edges, the block arrow |
| `crates/scene/src/edge.rs` | `mxgraph/src/shape/mxConnector.js`, `mxPolyline.js`, `mxShape.js`; `mxgraph/src/view/mxGraphView.js`; `js/grapheditor/Shapes.js`, `Graph.js` | `9d42d1c` | Connector painting with markers, the filledEdge, wire and pipe passes, bounding boxes (points box or painted box), label anchor, cells attached to edges, edges as terminals |
| `crates/routing/src/polyline.rs` | `mxgraph/src/shape/mxShape.js`, `mxPolyline.js` | `9d42d1c` | Waypoint filter and line path with rounded corners |
| `crates/shapes/src/lib.rs`, `basic.rs`, `cylinder.rs`, `actors.rs`, `flowchart.rs`, `uml.rs`, `containers.rs` | `mxgraph/src/shape/mxRectangleShape.js`, `mxRhombus.js`, `mxTriangle.js`, `mxHexagon.js`, `mxCloud.js`, `mxActor.js`, `mxLine.js`, `mxDoubleEllipse.js`, `mxCylinder.js`, `mxSwimlane.js`, `mxLabel.js`; `js/grapheditor/Shapes.js` | `9d42d1c` | Geometry of the built-in and general shapes as paint parts: basic shapes, cylinders, actors, notes, cards, flowchart and UML shapes, block arrows, swimlane, table, table row, partial rectangle. No stencil file read |
| `crates/shapes/src/canvas.rs` | `mxgraph/src/util/mxAbstractCanvas2D.js`, `mxUtils.js`; `mxgraph/src/shape/mxShape.js`; `js/grapheditor/Shapes.js` | `9d42d1c` | Path building as the upstream canvas does it: `arcTo` as curves (`arcToCurves`), `addPoints` with rounded corners |
| `crates/shapes/src/named.rs` | `mxgraph/src/view/mxStylesheet.js`; `js/grapheditor/Graph.js`; `resources/default.xml` values | `9d42d1c` | Named styles of the default stylesheet (`text`, `group`, `swimlane`, `label`, `icon`, `image`, `line`, the colour names and others) and how `getCellStyle` merges them. Data and merge order only |
| `crates/shapes/src/label_bounds.rs` | `mxgraph/src/shape/mxShape.js`, `mxDoubleEllipse.js`; `mxgraph/src/util/mxUtils.js`; `js/grapheditor/Shapes.js` | `9d42d1c` | Label bounds and margins per shape (`getLabelBounds`, `getLabelMargins`, `getDirectedBounds`) |
| `crates/scene/src/vertex.rs` | `mxgraph/src/view/mxCellRenderer.js`; `mxgraph/src/shape/mxShape.js`, `mxImageShape.js`; `mxgraph/src/util/mxSvgCanvas2D.js`, `mxUtils.js` | `9d42d1c` | `inherit` colours (`resolveColor`), `direction` (paint bounds, shape rotation, flips, bounding box), image placement and aspect, bounding box of edge shapes on a vertex |
| `crates/scene/src/table.rs` | `js/grapheditor/Graph.js`, `Shapes.js`; `mxgraph/src/view/mxGraph.js` | `9d42d1c` | Table grid lines (`visitTableCells`, `getTableLines`), the lines a filled cell paints again (`paintTableCellLines`), `getActualStartSize` |
| `crates/shapes/src/rounding.rs` | `mxgraph/src/shape/mxShape.js`; `js/grapheditor/Shapes.js` | `9d42d1c` | Rounded corners of polygon outlines (`addPoints`, `getArcSize`), the glass highlight (`paintGlassEffect`, `paintGlassEffectPath`) |
| `crates/rough/src/lib.rs` | `js/rough/rough.min.js` (rough.js 4.6: `generator`, `renderer`, `math`, the fillers; hachure-fill, path-data-parser, points-on-curve) | `9d42d1c` | MIT, Copyright (c) 2019 Preet Shihn; a bundled library with its own licence (R2), the licence text is in the file header. The seeded hand-drawn generator: rectangle, ellipse, path, line, polygon, the hachure, zigzag, cross-hatch, dashed, zigzag-line and solid fills. Not ported: arc, curve, the dots fill |
| `crates/scene/src/sketch.rs` | `js/diagramly/Editor.js`; `js/grapheditor/Shapes.js`; `js/export.js` | `9d42d1c` | The rough canvas of the sketch style: seed, options, fill style choice, fill limits, which canvas calls are roughened and how they are painted, the painted bounding box, the export's view translate. Not ported: `sketchStyle=comic` |
| `crates/scene/src/paint.rs` | `mxgraph/src/shape/mxShape.js`; `mxgraph/src/util/mxSvgCanvas2D.js`; `js/grapheditor/Graph.js` | `9d42d1c` | Paint of a cell: stroke width and dash pattern (`getCurrentStrokeWidth`, `createDashPattern`), opacities, gradient directions (`createSvgGradient`), shadow style and bounding box (`getShadowStyle`, `augmentShadowBoundingBox`), caps and joins. The blur and the colour grammar are written from the CSS specifications, not ported |
| `crates/scene/src/placeholders.rs` | `js/grapheditor/Graph.js` | `9d42d1c` | Label placeholders (`placeholders="1"`): properties of the cell and its ancestors, `%id%`, `%page%`; clock variables left as written |
| `crates/scene/src/lib.rs` | `js/export.js`; `mxgraph/src/shape/mxShape.js`, `mxConnector.js`; `mxgraph/src/view/mxGraphView.js`; `mxgraph/src/util/mxImageExport.js` | `9d42d1c` | Partial: export bounds, bounding boxes, screen offset, edge style options, per-cell bounding boxes with the stroke offset of `getSvgShapeOffset` (`Scene::cells`) |
| `crates/scene/src/label.rs` | `mxgraph/src/util/mxSvgCanvas2D.js`; `mxgraph/src/shape/mxText.js`, `mxSwimlane.js`; `mxgraph/src/view/mxCellRenderer.js`, `mxGraphView.js`; `js/grapheditor/Graph.js` | `9d42d1c` | Label box placement and spacing; for HTML labels the flex container styles of `createCss` and `updateTextNodes`, label bounds including swimlane titles and `horizontal=0`, rotation, bounding box. The HTML and CSS layout in `crates/text` is written from measurements of the reference browser, not ported |
| `crates/app/src/hit.rs` | `mxgraph/src/shape/mxShape.js`, `mxPolyline.js`, `mxSwimlane.js`; `mxgraph/src/util/mxSvgCanvas2D.js`; `mxgraph/src/handler/mxGraphHandler.js`; `mxgraph/src/view/mxGraph.js`; `js/grapheditor/Graph.js` | `9d42d1c` | Which painted parts take pointer events, stroke tolerance, which cell a click selects (outermost group first), rubber-band containment. Reimplemented against the display list; no code copied |
| `crates/app/src/geometry.rs` | `mxgraph/src/handler/mxVertexHandler.js`; `mxgraph/src/view/mxGraph.js`; `mxgraph/src/model/mxGeometry.js`; `mxgraph/src/util/mxUtils.js`; `js/grapheditor/Graph.js` | `9d42d1c` | Resize bounds per handle (grid, aspect, centred, rotated cells, minimum bounds from children), move with relative children and edge-label cells, rotation handle and angle snapping, recursive resize of groups, extending parents. Test values taken by running the upstream functions |
| `crates/app/src/guides.rs` | `mxgraph/src/util/mxGuide.js`; `mxgraph/src/handler/mxGraphHandler.js`; `js/grapheditor/Graph.js` | `9d42d1c` | Alignment guides, equal-distance guides, tolerances, snapping to the grid when no guide wins |
| `crates/app/src/edit.rs` | `mxgraph/src/handler/mxGraphHandler.js`, `mxVertexHandler.js`; `mxgraph/src/view/mxGraph.js`; `js/grapheditor/Graph.js`, `Actions.js`, `EditorUi.js` | `9d42d1c` | Drag gestures (live preview limit, modifiers), delete with freed edge ends, duplicate, order, group and ungroup actions, rewritten as replica operations |
| `crates/app/src/connect.rs` | `mxgraph/src/handler/mxConstraintHandler.js`, `mxConnectionHandler.js`; `mxgraph/src/view/mxGraph.js`, `mxGraphView.js`; `mxgraph/src/shape/mxRectangleShape.js`, `mxEllipse.js`, `mxTriangle.js`, `mxHexagon.js`, `mxCylinder.js`; `js/grapheditor/Graph.js`, `Shapes.js` | `9d42d1c` | Connection points of the shapes and the `points` style, outline constraint, hover arrow placement, label point along a route and its inverse (`getPoint`, `getRelativePoint`). Translated; test values measured in draw.io |
| `crates/app/src/edges.rs` | `mxgraph/src/handler/mxConnectionHandler.js`, `mxConstraintHandler.js`, `mxEdgeHandler.js`, `mxElbowEdgeHandler.js`, `mxEdgeSegmentHandler.js`; `mxgraph/src/view/mxGraph.js`; `mxgraph/src/model/mxGraphModel.js`; `js/grapheditor/Graph.js` | `9d42d1c` | Drawing edges, handles of a selected edge, reconnecting, waypoints, segments, label move, `keepEdgeLabelPositions`, hover arrows' collision test, rewritten as replica operations |
| `crates/replica/src/apply.rs` | `mxgraph/src/view/mxGraph.js`; `mxgraph/src/util/mxUtils.js` | `9d42d1c` | Behaviour of delete (attached edges freed or removed), group and ungroup (`removeCells`, `cellsRemoved`, `groupCells`, `ungroupCells`, `translateCell`), rewritten as operations on the CRDT-backed model; style keys set in place or appended (`setStyle`) |
| `crates/replica/src/graph.rs` | `mxgraph/src/model/mxGraphModel.js`, `mxGeometry.js`; `mxgraph/src/view/mxGraph.js`; `mxgraph/src/util/mxUtils.js`; `js/grapheditor/Graph.js` | `9d42d1c` | draw.io's structural rules over a plain copy of a page: edge parent kept at the nearest common ancestor of its ends, cells added and removed, parents extended, freed edge ends, group bounds, ungroup, rotation of groups, fold with alternate bounds and preferred size. The result is written to the replica as a difference |
| `crates/compat-drawio/src/clipboard.rs` | `js/grapheditor/Graph.js`; `js/diagramly/EditorUi.js`, `Editor.js`; `mxgraph/src/view/mxGraph.js`; `mxgraph/src/model/mxGraphModel.js`; `mxgraph/src/util/mxClipboard.js` | `9d42d1c` | Clipboard XML: `encodeCells`, `cloneCells` and `restoreClone` (absolute geometry, dropped terminals), `copyXml` / `copyCells`, the forms `pasteCells`, `importXml` and `extractGraphModel` accept, `importGraphModel` (layers), `getBoundingBoxFromGeometry`, `translateCell`. Rewritten against the model and the exporter |
| `crates/library/src/catalogue.rs` | `js/grapheditor/Sidebar.js`; `js/diagramly/Editor.js` | `9d42d1c` | Data: names, search tags, default styles, labels and sizes of the single-cell entries of the General and UML palettes (`addGeneralPalette`, `addUmlPalette`, `createVertexTemplateEntry`, `createEdgeTemplate`, `Editor.defaultTextStyle`). No stencil file read |
| `crates/compat-drawio/src/embed.rs` | `js/diagramly/Editor.js`; `js/grapheditor/Editor.js`, `EditorUi.js` | `9d42d1c` | Editable images: `writeGraphModelToPng` (`tEXt`, `zTXt`, `pHYs`), `extractGraphModelFromPng`, `parsePng`, `extractGraphModel` (`content` of an SVG). Chunk CRC written from the PNG specification |
| `crates/export/src/lib.rs` | `js/diagramly/EditorUi.js`, `Menus.js`; `js/export.js` | `9d42d1c` | Export options and defaults of `exportImage`, `exportSvg`, the `exportPng` and `exportSvg` actions and the command line; `getPngFileProperties` |
| `crates/export/src/frame.rs` | `js/grapheditor/Graph.js`; `js/diagramly/Editor.js`; `js/export.js` | `9d42d1c` | Image size and translation of `getSvg`, `exportToCanvas`, `addSvgShadow` and the command line's PNG path |
| `crates/export/src/raster.rs` | `js/diagramly/Editor.js`; `js/grapheditor/Editor.js` | `9d42d1c` | PNG background, grid (`createSvgGrid`, `getGridLineDistance`) and shadow (`updateShadowFilter`) as `exportToCanvas` draws them. The blur is written from the CSS filter's definition, not ported |
| `crates/export/src/svg.rs` | `js/grapheditor/Graph.js`; `js/diagramly/Editor.js` | `9d42d1c` | SVG root, background, grid pattern and shadow filter of `getSvg` and `createSvgNode`; all pages with views (`createSvgWithViews`, `getSvgViewIds`, `getSvgViewName`) |
| `crates/export/src/copy.rs` | `js/diagramly/EditorUi.js`, `Editor.js`; `js/grapheditor/Editor.js` | `9d42d1c` | The diagram copy an editable image carries: `getFileData`, `getXmlFileData`, `createFileData`, `getGraphXml`; the page ID is generated, not `Editor.guid`'s random one |

Upstream paths are relative to `src/main/webapp/`.

## Bundled fonts

`assets/fonts/liberation/` holds Liberation Fonts 2.1.5 under the SIL Open Font License
1.1 (licence and authors files alongside). Version 2.x is required: the 1.x series that
some distributions still ship is GPL-licensed with a font exception and must not be
added here. The reference container installs these same files.

The families an Excalidraw scene names (07-excalidraw, "Text") are bundled as well.
The owner approved shipping exactly these on 2026-12-28. Every file was fetched on
2026-12-28 from the source below and is byte-identical to it; nothing was converted,
subset or merged. The licence was checked in the repository and in each font's name
table. `assets/fonts/SHA256SUMS` lists the font files' checksums.

| Folder under `assets/fonts/` | Font files | Version | Source | Licence, with its files alongside |
|---|---|---|---|---|
| `excalifont/` | `Excalifont-Regular.woff2` | 1.000 | `excalidraw/excalidraw` at `b479f3bd6553be5730e3b60beb8eee5bd9905b37`, `packages/excalidraw/fonts/woff2/Excalifont/` | OFL 1.1, no reserved name. `LICENSE` is the copyright line and the licence text of the font's own name table (IDs 0 and 13); the repository has no licence file for the font and repeats the same text in `packages/excalidraw/fonts/Excalifont/index.ts` |
| `virgil/` | `Virgil-Regular.woff2` | 001.001 | `excalidraw/excalidraw` at `65d0ecd9010eb5aaba3e504ca7c5bf851e36489e`, `packages/excalidraw/fonts/Virgil/` | OFL 1.1, reserved name Virgil. `LICENSE.md` from `excalidraw/virgil` at `3d4c829dc85b455d4646631ac52bc1517df04217` |
| `cascadia-code/` | `CascadiaCode-Regular.ttf` | 2407.024 | `microsoft/cascadia-code` release `v2407.24`, `CascadiaCode-2407.24.zip`, `ttf/static/` | OFL 1.1, reserved name Cascadia Code. `LICENSE` from the repository at tag `v2407.24` |
| `nunito/` | `Nunito[wght].ttf` (variable; used at weights 400 and 700) | 3.602 | `google/fonts` at `d50d12f162efc7bde4ce60f64b03949c56c9f317`, `ofl/nunito/`; the same bytes as `googlefonts/nunito` at `8c6a9bb9732545b9ed53f29ec5e1ab0ff53c4e6f`, `fonts/variable/` | OFL 1.1, no reserved name. `OFL.txt` from `google/fonts`; `AUTHORS.txt` and `CONTRIBUTORS.txt` from `googlefonts/nunito` |
| `lilita-one/` | `LilitaOne-Regular.ttf` | 1.002 | `google/fonts` at `d50d12f162efc7bde4ce60f64b03949c56c9f317`, `ofl/lilitaone/` | OFL 1.1, reserved name Lilita. `OFL.txt`, `FONTLOG.txt` |
| `comic-shanns/` | `ComicShanns-Regular.ttf` (upstream file name `comic shanns 2.ttf`; renamed, bytes unchanged) | v2 | `shannpersand/comic-shanns` at `b98eee0894464de98754d6c89ffdfb8c29ce9e45`, `v2/` | MIT. `LICENSE` |
| `assistant/` | `Assistant-Regular.ttf`, `Assistant-Bold.ttf` | 3.000 | `TypeNetwork/Assistant` at `2b5ffdccb0216ccbdbdc8a623f3b935fc5b5e04a`, `fonts/ttf/` (the upstream `google/fonts` names for `ofl/assistant`) | OFL 1.1, reserved name Source (of Source Sans Pro, which Assistant derives from and does not use). `OFL.txt`, `AUTHORS.txt`, `CONTRIBUTORS.txt` |

Rules these files follow, and any later font must:

- Fonts are shipped unmodified. The OFL lets a modified font keep its name only when
  no name is reserved, and a change of format counts as a modification. Excalifont and
  Virgil are published as WOFF2 only, so the WOFF2 files are shipped as they are and
  decompressed in memory when first used (`wuff`, MIT, with `brotli-decompressor`,
  BSD-3-Clause or MIT; both pass `deny.toml`). Current Excalidraw splits Excalifont
  into seven subset files; the commit named above is the last one with the whole font
  in one file, and it covers the same 561 characters as the seven together.
- The licence text travels with every copy: beside the files here, and in a build
  under `licenses/fonts/<family>/` of the editor's static files
  (`scripts/build-app.sh`), which the Docker image serves. `NOTICE` names each family.
- Cascadia Code's name table opens its licence field with Microsoft's general font
  wording ("Any other use is prohibited") and then states that the licence based on
  the SIL Open Font License applies and gives its terms; the licence URL field, the
  repository's `LICENSE` and its README all say OFL 1.1, and the font's embedding
  flags allow everything. It is shipped on the repository's licence. Listed for the
  legal review (L4).

## Open items

- L1: Resolved 2026-12-14. Readable source exists at the pinned commit:
  `mxgraph/src/**` (core: `view/mxEdgeStyle.js`, `view/mxPerimeter.js`,
  `shape/*.js`, `util/mxSvgCanvas2D.js`) and `js/grapheditor/Shapes.js`, `Graph.js`.
  The `*.min.js` bundles are not needed.
- L2: Inventory third-party libraries bundled upstream that we might port from.
- L3: Decide whether we publish a stencil-pack artifact at all, or only ship the fetch script.
- L4: Legal review before first public release.
