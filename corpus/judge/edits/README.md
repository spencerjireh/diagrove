# Edit cases

Judging cases for the edited-document round trip (docs/specs/12-evals.md, E6). Every
file here was written for this purpose by the judge (R4); nothing comes from draw.io's
templates, stencils or anyone's diagrams. The expected files are draw.io's own saves of
these self-authored sources.

## A case

| File | What it is |
|---|---|
| `NAME.drawio` | The source file |
| `NAME.ops.json` | The script: a JSON array of operations in the JSON form of `diagrove_replica::Op` (03-document-model, "JSON form"), every field written out |
| `NAME.expected.drawio` | What the file must be after the script. Absent for a script that must be refused |
| `NAME.expected.ref.png`, `NAME.expected.pN.ref.png` | draw.io's render of the expected file, one per page |

`manifest.tsv` has one row per case: `case`, `expect` (`result` or `rejected`), `ids`
(`given`: the script names every id it creates; `generated`: it leaves at least one to
the editor; `-`: it creates none), `oracle` and `what` (one sentence).

A page is named in a script by the `id` of its `<diagram>`; every page of every source
has a unique one.

## Where the expected files come from

`scripts/reference/edit.sh corpus/judge/edits` rebuilds all of them:

1. `edit-driver.js` loads each source into the draw.io editor of the pinned reference
   container, visits every page, and takes the file as draw.io saves it before any edit
   (the baseline). It then performs the script through draw.io's own model and editor
   calls (table below) and takes the file again (the edited save).
2. `diagrove edits --build-expected` writes the expected file: the source, with exactly
   what changed between the baseline and the edited save applied to it. So the expected
   file has draw.io's result for everything the edit touches and the source's own text
   for everything else, including what draw.io would have rewritten or dropped on a
   plain open and save.
3. The driver loads each expected file into draw.io and saves it again;
   `--check-resaved` requires that save to equal draw.io's edited save (file stamps and
   the scroll position `dx`, `dy` apart). This proves the expected file is, to draw.io,
   the document draw.io itself produced.
4. `render.sh` renders every expected file.

The expected files are regenerated only when the reference environment's draw.io
changes; the version they were made with is 32.8.3 (the container's pinned image).

## What draw.io call each operation is

| Operation | In draw.io |
|---|---|
| `CreateElement` | `new mxCell` with the given value, style, geometry and flags, then `graph.addCell(cell, parent, index, source, target)`; custom properties through `graph.setAttributeForCell` |
| `DeleteElements` | `graph.removeCells(cells, include_edges)` |
| `Move` | `graph.moveCells(cells, dx, dy)`; for a cell with relative geometry, the geometry's `x`, `y` are set |
| `Resize` | `graph.resizeCell(cell, bounds)` |
| `Rotate` | `graph.setCellRotation`, what the Arrange panel's rotation field calls (the `rotation` style key) |
| `SetOffset` | the geometry's `offset` point is set |
| `SetStyle` | `graph.setCellStyles(key, value)`; a bare token through `mxUtils.addStylename`, removal of one through `removeStylename` |
| `ReplaceStyle` | `graph.setCellStyle(style)` |
| `SetLabel`, `SpliceLabel` | `graph.cellLabelChanged(cell, text)`; a splice is the label with the range replaced, counted in Unicode scalar values |
| `Reparent` | keeping the position: `graph.moveCells(cells, 0, 0, false, parent)` and an order change when a place is named; otherwise the cell is added under the parent with its geometry as it is |
| `Reorder` | `graph.orderCells` for front and back; `model.add(parent, cell, index)` for a place next to a sibling |
| `SetTerminal` | `graph.connectCell(edge, terminal, isSource)`; the free point is set on the geometry |
| `SetWaypoints` | the geometry's `points` are replaced |
| `Group` | `graph.createGroupCell` (or a cell with the style given) and `graph.groupCells(group, 0, cells)` |
| `Ungroup` | `graph.ungroupCells([group])`, then what the editor's Ungroup action does to a group that stays |
| `SetFlag` | `model.setVisible`; `graph.foldCells` for collapsed; `model.setConnectable` |
| `SetProperty` | `graph.setAttributeForCell(cell, key, value)` |
| `AddLayer`, `RemoveLayer` | `graph.addCell(new mxCell(name), root)`; `graph.removeCells([layer], false)` |
| `AddPage`, `RemovePage`, `RenamePage`, `MovePage` | `ui.insertPage(ui.createPage(name, id), index)`, `ui.removePage`, the `RenamePage` change, `ui.movePage` |
| `SetPageSettings` | `ui.setPageFormat`, `ui.setBackgroundColor`, `graph.setGridEnabled`, `ui.setShadowVisible`, `ui.setMathEnabled`, each only where the setting differs |

The `oracle` column says `draw.io` where the call above is what the draw.io interface
itself does for that edit. It says `format; ...` where the interface has no single
action for the operation and the expectation is the file format's meaning, written by
draw.io's model call; and `interface: ...` for a script that must be refused, where the
oracle is the operation interface's documented list of refusals (03-document-model,
"Operations") and the expectation is that no output file is written.

## What the cases found draw.io does

These are draw.io's behaviours as the expected files record them. Several differ from
what 03-document-model currently says Diagrove's operations do; the cases hold the
editor to draw.io.

- **Delete, edges kept.** The freed end gets a point where the edge met the deleted
  shape's outline as drawn (for example `113.33333333333326`), not the centre of the
  shape.
- **Edges follow their ends.** After any change of an end or of a parent (connect,
  reparent, group, create), an edge is moved to the nearest common ancestor of its two
  ends, and its points are shifted to stay where they were on the page.
- **Parents grow.** A child added, moved by reparenting or resized past its parent's
  bounds extends the parent (`extendParentsOnAdd`, `extendParents`); a plain move does
  not (`extendParentsOnMove` is off).
- **Move disconnects nothing here.** A moved shape's edges stay connected and keep
  their waypoints; an edge moved on its own would be disconnected, and no case does it.
- **Group.** The group cell has `value=""`, `style="group"`, `connectable="0"`, the
  bounds of its members as written (rotation is not taken into account), and goes in
  front of its parent's other children; members keep their order and become relative
  to it. An edge whose two ends are members moves into the group.
- **Ungroup.** Children go to the group's parent in front of its other children. A
  group that is drawn (it has a fill or a stroke) is not removed: it stays as a shape
  with `container=0`. An edge that ended on a removed group is removed with it. A
  child with relative geometry gets absolute geometry.
- **Collapse and expand** swap the geometry with `mxRectangle as="alternateBounds"`,
  creating it where there was none.
- **Custom property on a plain cell** wraps it in `UserObject`, which takes the `id`
  and the label (as `label`). Removing the last property leaves the wrapper.
- **Showing a cell** removes `visible="0"`; `visible="1"` is never written.
- **Reconnecting an end** changes `source` or `target` and nothing else: fixed exit
  and entry points in the style stay, and so does a free point of that end.
- **An edge draw.io cannot show** (on a hidden layer) is removed when one of its ends
  is deleted, even when edges are to be kept.
- **New page** has a root, one layer, and draw.io's default page settings.
- **Unknown attributes** on a cell or geometry survive every edit of that cell.

## What no case does, and why

Cases avoid points where the operation interface does not yet say what happens, or
where draw.io has no behaviour to copy, so that a case never judges a guess:

- disconnecting an end without giving a point; moving an edge with `Move`;
- a style value that is empty or contains `=`; repeated style keys; a rotation that is
  negative or 360 or more;
- grouping one cell; creating a `Structural` element; `passthrough` on create;
- a page without an `id`, two pages with the same `id`, a file that is a bare
  `mxGraphModel`;
- a property key that is not an XML name;
- an unknown element directly under `<root>`: draw.io reads any element there as a
  cell, so a file with one is not a file draw.io can edit as written;
- deleting both ends of an edge in one operation while keeping the edge: draw.io's own
  save then still names one deleted cell as `target`, a reference to nothing that it
  drops on the next load. The case deletes the two ends one after the other instead.

- a label of several right-to-left words, or one right-to-left word followed by other
  text: Diagrove's viewer panics on it (`crates/text/src/paint.rs`, a byte range across a
  character boundary), and `crates/replica/tests/corpus.rs` renders every judging file.
  The right-to-left case is one word until that is fixed.

`.no-viewer-parity` keeps these files out of the render-parity tiers: they are edit
inputs, and many differ from one another by one attribute.
