# Feature inventory (`features.tsv`)

`features.tsv` lists the names of the draw.io features that are defined in upstream
code, one per row: `kind`, `name`, `source`. It is generated, not edited:

```bash
scripts/extract-upstream-features.py /path/to/drawio-clone
```

The clone is read in place, outside this repository, and must be at the commit pinned
in [01-licensing](../docs/specs/01-licensing.md):
`jgraph/drawio` at `9d42d1cbb3b3043971f8fbebf5b2e932db154897`. The script refuses any
other commit, and `--check` fails if the committed file is out of date. Only names are
extracted (they are identifiers a compatible reader has to know); no code and no
stencil data is read into the output. The docstring of the script shows a sparse clone
that is enough.

| Kind | Rows | Where the names come from |
|---|---|---|
| `shape` | 112 | `mxCellRenderer.registerShape` in `mxgraph/src/**` (16 names) and `js/grapheditor/Shapes.js` (97 names; `hexagon` is registered in both) |
| `style-key` | 315 | The 153 `mxConstants.STYLE_*` values, plus 162 more keys read as literals from a style in `Graph.js` and `Shapes.js` (`mxUtils.getValue(style, 'key')` and similar, `style['key']`) |
| `edge-style` | 9 | `mxStyleRegistry.putValue(name, mxEdgeStyle.*)` |
| `perimeter` | 17 | `mxStyleRegistry.putValue(name, mxPerimeter.*)` |
| `marker` | 22 | `mxMarker.addMarker` |

`source` is the upstream file relative to `src/main/webapp/`.

## Not in the file

- **Stencil libraries are not enumerated**, by the licensing rules (R3). As a count
  only: upstream code registers 50 stencil library keys (`mxStencilRegistry.libraries`
  in `js/diagramly/Editor.js`), which name 44 stencil XML files between them; further
  libraries are resolved by name at run time and are not counted. At the pinned commit
  the stencil XML itself is not in the repository as files (it ships inside a minified
  bundle).
- **Library shape code** under `shapes/**/*.js` makes another 714 `registerShape`
  calls (names of the form `mxgraph.<library>.<shape>`). They are outside the scope
  given for this file and are not listed. Files that use them will show up in the
  census as shapes "not in inventory".
- Style keys read only in other upstream files (`Format.js`, `Editor.js`, the layout
  code) are not extracted. Keys that are built at run time (string concatenation) cannot
  be found by reading literals.
- Values of style keys (for example the values `align` accepts) are not listed.

## What Diagrove handles

```bash
scripts/feature-coverage.py --list
```

reads the renderer's source and counts which inventory names it recognises. On
2026-12-15, before the HTML label work:

| Kind | Upstream | Recognised | How it is derived |
|---|---|---|---|
| `shape` | 112 | 8 | Arms of the `shape=` match in `ShapeKind::from_style` that are not `Unknown`: `rectangle`, `label`, `ellipse`, `rhombus`, `triangle`, `hexagon`, `cylinder3`, `parallelogram`. `label` is drawn as a plain rectangle, so 7 are drawn in full. Plain edges work but `connector` is not matched by name and is not counted |
| `edge-style` | 9 | 8 | Literals in `EdgeStyle::from_style`; missing: `sequenceEdgeStyle` |
| `perimeter` | 17 | 4 | Literals in `Perimeter::from_style` plus `centerPerimeter` |
| `marker` | 22 | 9 | Literals in `marker::is_supported` |
| `style-key` | 315 | 59 to 91 | Approximate. 59 keys are passed as a literal to a style getter; 91 appear as any string literal in the scene, shapes, routing or text crates, which also counts words that are values elsewhere (`left`, `top`, `line`) |

Recognised means the name selects behaviour in the code. It does not mean the feature
renders with parity; the parity corpus measures that. For style keys it means the key
is read, including the keys read only to report that they are not rendered yet
(`shadow`, `sketch`, `glass`, `gradientColor`).
