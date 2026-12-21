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
