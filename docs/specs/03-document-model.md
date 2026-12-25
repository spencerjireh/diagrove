# 03 Document model

Status: decided for M2 (2026-12-16). DM1 to DM4 are closed; the decisions and the
measurements behind them are at the end of this file.

## Requirements

1. Represents everything in a `.drawio` file without loss (D7).
2. Merges concurrent edits predictably (D4, D5).
3. Carries content draw.io has no concept of: live blocks, sketch shapes from Excalidraw.
4. Stable under agent edits: every element has a durable ID an API caller can refer to.

## Two forms of one document

- The plain document, `diagrove_model::Document` (`crates/model`): pages, each a list of
  `Element` in document order. It is what the importer produces and what the scene
  builder, the exporter and a UI read. It has no history and no merge behaviour.
- The replica, `diagrove_replica::Replica` (`crates/replica`): one participant's editable
  copy. The document is stored in a CRDT (Loro, DM1). The replica applies operations,
  reports changes, undoes and redoes, and exchanges updates with other replicas.

The plain document is a deterministic function of the CRDT state. A replica keeps one up
to date incrementally from storage events, on the same path for local operations, undo,
redo and remote updates, and offers it as `Replica::document()`. Reading a document
therefore never touches the CRDT, and code written against the read-only model of M1
works unchanged on an edited document. `Replica::rebuilt_document()` derives the same
value from storage alone; the tests compare the two after every step.

## Structure

```
Document
  passthrough
  pages: ordered list of Page
Page
  key (stable handle), id, name
  settings: page width and height, background, grid, shadow, math
  passthrough
  elements: list of Element in document order (= z-order, back to front)
Element
  id, parent (element ID; none for the page's root element)
  kind: Structural (the root and the layers) | Shape | Edge
  label: source text, plain or HTML markup
  style: draw.io style string, parsed (see Style)
  geometry: x, y, width, height, relative, offset,
            source point, target point, waypoints, alternate bounds
  source, target: element IDs (edges)
  visible, connectable, collapsed
  metadata: custom properties, ordered key/value
  passthrough
```

Layers are the `Structural` children of a page's root element; groups and containers are
shapes that have children. There is no separate layer or group record, exactly as in a
`.drawio` file, so nothing is lost or invented in either direction. A live block (M5) is a shape with the
property `mermaid` = `block` whose label is its source; its generated shapes are derived
and not stored (06). Sketch shapes (M6) will be a further element kind; the schema
version (DM4) is the way in.

## Style

A style is the draw.io style string, parsed into an ordered list of entries
(`diagrove_style::Style`) that prints back exactly what was read, unknown keys included.
Typed access (`get`, `number`, `bool`, colours) is by key on top of that list.

In storage an element's style is the string it was created with plus a map of per-key
overrides (a value, the bare token, or "removed"). The effective style is the base with
the overrides applied in key order. Two consequences:

- A style nobody edits prints back byte for byte.
- Two people who change different style keys of one element both keep their change;
  the same key is last-writer-wins.

`ReplaceStyle` writes a new base and clears the overrides.

## Passthrough

Each level (document, page, element) has a passthrough bag of string key/value pairs
holding source data the editor does not interpret. The contract with the exporter is
DC5 in 04-drawio-compat: keys starting with `#` are source text kept for lossless export,
other keys are XML attributes. Rules:

- Passthrough is preserved across edits to the same element. The replica stores each bag
  as one value and never changes it after creation.
- Deleting an element deletes its passthrough.
- A new element has whatever `ElementInit::passthrough` gave it (empty by default).
- Passthrough is never shown in the UI except in a raw "edit data" dialog.

## IDs and ordering

- Element IDs are unique per page, not per document: every page of a `.drawio` file has
  cells `0` and `1`. Pages are addressed by a stable page key: the diagram ID, whatever
  string it is, or a generated key for a page with no ID or with one an earlier page already has.
  IDs from an imported file are kept.
- New IDs are `<peer>-<counter>` in hexadecimal and decimal, so two replicas never
  generate the same one. A caller may also choose the ID.
- Two replicas can still create the same chosen ID concurrently. Every replica then
  resolves it the same way: the element whose storage node is smallest keeps the ID, the
  others read `<id>#<counter>@<peer>`.
- Order is one sequence per page, the document order of the file, held as a fractional
  key per element (`diagrove_model::order`; keys are base-62 strings, a new key can
  always be made between two others). Ties are broken by ID. A subtree is moved by
  giving its members new keys as a block, so a page that is in tree order stays in tree
  order. Concurrent inserts at the same place both survive, next to each other.

## Storage layout (schema 1)

```
meta            map: schema, pt (document passthrough), countPages (the file's
                  `pages` attribute follows the number of pages)
pages           map: hex(page key) -> true | false (false: removed)
page:<cid>      map: id, name, ord, root, pw, ph, bg, grid, shadow, math, pt
tree:<cid>      movable tree; one node per element, node data:
                  id, k (kind), ord, label (text), style0, style (map),
                  geo, pos [x, y], size [w, h], rel, off, sp, tp, pts, alt,
                  src, tgt, vis, conn, coll, props (map), props0 (key order), pt
```

- Parentage is the tree. A move is one tree operation; the library refuses a move that
  would make a cycle, and when two replicas make moves that are each valid but form a
  cycle together, every replica drops the same one. An element is never in two places.
- Deleting an element deletes its node, and with it the subtree. Undo brings the same
  nodes back, with any edit another replica made to them in the meantime.
- Every other key is a last-writer-wins register, except labels (text) and the style and
  custom property maps (last-writer-wins per key).
- A style map entry is `[value, ord, append]`: entries apply to the source style in
  `ord` order, an appended entry going to the end of the string; a key set in place
  keeps its `ord`, a key appended or removed takes an `ord` after every other. Entries written before this (a bare value) read as
  `ord` empty, in key order, as before. The schema number is unchanged: old documents
  read the same.
- No string from a file or a caller is used as a storage name as it is. Page keys can
  be any string (a file may give a page an empty ID, or one with `/` or NUL, which
  storage refuses in container names, or a very long one: a snapshot with a root
  container name of 64 KiB or more cannot be loaded). `<cid>` is `k` followed by the
  hexadecimal of the key's bytes for keys up to 512 bytes, and `h` followed by the
  SHA-256 of the key for longer ones; the `pages` map has the whole key. Element IDs,
  layer IDs, names and custom property names are only ever map keys or values, which
  take any string. A property test over arbitrary strings covers snapshots, shallow
  snapshots and updates (`crates/replica/tests/ids.rs`).
- Pages live in containers named by page key rather than nested in a list, because undo
  and redo re-create nested containers with new identities; a page's key is never
  reused, and a removed page is a `false` entry.

## Operations

Every edit is an `Op` value passed to `Replica::apply` (one operation, one undo step) or
`Replica::transact` (several, all or nothing, one undo step).

| Operation | Effect |
|---|---|
| `CreateElement` | New shape or edge under a parent, at a place in z-order |
| `DeleteElements` | Removes elements with their subtrees; see below for attached edges |
| `Move`, `Resize`, `Rotate`, `SetOffset` | Geometry (`rotation` is a style key, as in draw.io) |
| `SetStyle`, `ReplaceStyle` | One style key; the whole style |
| `SetLabel`, `SpliceLabel` | Whole label (stored as the smallest text edit); a range edit |
| `Reparent` | New parent, optionally keeping the position on the page |
| `Reorder` | Top, bottom, above or below a sibling |
| `SetTerminal` | Connects an end to an element, or disconnects it to a free point |
| `SetWaypoints` | Replaces the waypoints of an edge |
| `Group`, `Ungroup` | As draw.io: the group goes on top of the parent, children become relative to it; ungroup moves children out and removes the group, with the edges attached to it, only if it draws nothing |
| `Detach` | Turns a live Mermaid block into ordinary elements: its generated shapes become real children of it, its label is emptied and its `mermaid` property removed (06, "Detach"). Refused (`Invalid`) when the element is not a live block or its source is refused |
| `SetFlag` | Visible, connectable, collapsed |
| `SetProperty` | Sets or removes one custom property |
| `AddLayer`, `RemoveLayer` | Layers; the last layer cannot be removed |
| `AddPage`, `RemovePage`, `RenamePage`, `MovePage`, `SetPageSettings` | Pages; the last page cannot be removed |

Validation happens before anything is written; a refused operation changes nothing and
returns an `OpError`. Refused: unknown page or element, an existing ID, a parent that
would create a cycle, a shape or edge directly under the root or a layer anywhere else,
a terminal that does not exist, is structural, or is the edge itself or inside it, a
sibling that is not a sibling, non-finite numbers, negative sizes, style keys or values
that cannot be printed (`;`, `=` in a key), grouping elements of different parents.

### Structural edits follow draw.io (EV-29)

Where this spec and draw.io disagreed, Diagrove follows draw.io (decided 2026-12-17,
EV-29). Structural operations run on a plain copy of the page through a port of
draw.io's model and graph rules (`crates/replica/src/graph.rs`, pinned commit
`9d42d1c`), and the replica then writes only the difference: created and removed
elements, parent changes, new order keys for the fewest elements that moved, and
changed fields. The rules, with the draw.io function each comes from:

- Edge parent (`mxGraphModel.updateEdgeParent`). After an add, a reparent, a terminal
  change or a group, every edge touched sits under the nearest common ancestor of its
  two ends and goes on top of that parent's children. An edge between two members of a
  group moves into the group; an edge whose end is inside the other end moves into that
  end. Edges with a free end are left where they are. One departure from draw.io: an
  edge never goes directly under a page's root (only layers may, "Invariants"); when
  both ends are one element whose parent is the root (an edge label moved into a
  layer), the edge stays where it is (2026-12-22, found by the replica's property test).
- Parents grow (`extendParent`, `extendParentsOnAdd`). Adding, reparenting or resizing
  a child of a shape that is not a layer grows the parent to cover the child's right
  and bottom edge. Nothing is ever constrained into its parent: draw.io's editor turns
  `constrainChildren` off. Coordinates may be negative.
- Delete (`removeCells`, `Graph.cellsRemoved`). With `include_edges: false` (the Delete
  key) an edge attached to a deleted element stays, loses that terminal and gets a free
  end point where its drawn route met the element (the end of the route draw.io's view
  computes, in the edge parent's coordinates). With `include_edges: true` (Ctrl+Delete)
  attached edges are deleted too, with their labels, and so are edges attached to those
  edges, transitively. Edges that are not shown are deleted with their ends in both
  cases. A parent that draws nothing (a `group`, `text` or `edgeLabel` style, or
  `transparentBounds=1`) goes when all its children go. Comments and other source text
  in front of a deleted cell stay, in front of the next cell that stays.
- Group (`groupCells`, `getBoundsForGroup`). Members are taken in document order. The
  group's bounds are the union of the members' geometry, including the free end points
  and waypoints of member edges, without rotation. The group goes on top of the
  parent, the members inside it in order, moved by the group's origin.
- Ungroup (`ungroupCells`, `Graph.removeCellsAfterUngroup`). Children move to the
  group's parent at the group's place, at absolute positions; a relative child gets its
  position from where draw.io draws it. The group is removed, with the edges attached
  to it, only if it draws nothing (no fill, no stroke, no image, or
  `transparentBounds=1`); a drawn group stays, empty.
- Rotate (`Graph.setCellRotation`, `rotateCell`). A rotatable group (a `group` that
  draws nothing) turns its children about its centre, rigidly, with draw.io's rounding;
  anything else gets `rotation` set to the angle normalised to 0 to 360.
- Fold (`cellsFolded`, `swapBounds`, `updateAlternateBounds`). Collapsing swaps the
  geometry with the alternate bounds; with none stored, the collapsed size is draw.io's
  preferred size for the cell (`getPreferredSizeForCell`: label size, spacing, the
  folding icon of a container, grid snapping), at least the swimlane's start size.
  Expanding swaps back. Alternate bounds are stored in the model and exported.
- Style keys (`mxUtils.setStyle`). Setting a key that is already in the style changes it
  in place; a new key goes at the end, in the order keys were set; removing a key and
  setting it again puts it at the end.
- Properties. Setting or removing a property wraps a plain cell in a `UserObject`, as
  draw.io does, and the wrapper stays.
- The file's `pages` attribute follows the number of pages when the source stated it
  correctly; a wrong count is kept as it was.

`Move` writes the geometry it is given and does not run through these rules; it is the
editor's gesture code that decides where a dragged cell lands (`crates/app`).

Two places keep the model valid where draw.io does not:

- A delete that removes both ends of an edge in different deleted subtrees (a shape and
  a container holding the other end) frees both ends. draw.io frees the first only and
  writes a reference to the deleted cell (seen through the reference container:
  `target="g1"` after deleting `b` and `g` in one call).
- The rules run on one replica. Concurrent edits merge field by field and can leave an
  edge under a parent that is no longer the common ancestor of its ends, or a parent
  smaller than its children; the next structural edit on that edge or parent restores
  the rule. Repairs on merge are not made, for the reason given under Invariants.

`apply` returns `Change` values: element added, removed or changed with a set of fields
(geometry, style, label, parent, order, terminals, properties, flags, passthrough); page
added, removed, changed, reloaded; pages reordered; document changed. Undo, redo and
`import` return the same. `PageReloaded` means "repaint the page" and is used when more
than 256 elements changed at once or a duplicate ID had to be resolved.

### JSON form

Operations have a JSON form, used by `diagrove apply` (below) and by anything else that
needs to write operations down. It is the plain serde mapping of the Rust types in
`crates/replica/src/ops.rs` (feature `serde` of `diagrove-replica`, `diagrove-model` and
`diagrove-geom`), with no renamed fields:

- An operation is an object with one key, the operation's name, whose value is an
  object of that operation's fields: `{"Move": {"page": ..., "id": ..., "to": ...}}`.
- Field names are the Rust field names (`include_edges`, `keep_position`, `group_id`,
  `source_point`, `page_width`).
- `Point` is `{"x": 0, "y": 0}`; `Rect` is `{"x": 0, "y": 0, "width": 0, "height": 0}`.
  Numbers may be written as integers; they are written back as floats.
- An `Option` is the value or `null`. An optional field may also be left out.
- Enums without data are strings: `Place` `"Top"`, `"Bottom"`; `End` `"Source"`,
  `"Target"`; `Flag` `"Visible"`, `"Connectable"`, `"Collapsed"`; `ElementKind`
  `"Shape"`, `"Edge"`, `"Structural"`; `StyleValue` `"Token"`, `"Unset"`.
- Enum values with data are an object with one key: `Place` `{"Above": "id"}`,
  `{"Below": "id"}`; `StyleValue` `{"Value": "text"}`.
- Lists of pairs (`properties`, `passthrough`) are arrays of two-element arrays:
  `[["key", "value"]]`.
- `at` and `delete` of `SpliceLabel` count characters (Unicode scalar values); `index`
  of the page operations counts pages from 0.

Fields that may be left out when reading, and what they are then: any `Option` field
(`null`); `place` (`"Top"`); in `init`: `label` and `style` (empty), `visible` and
`connectable` (`true`), `collapsed` (`false`), `properties` and `passthrough` (empty);
every field of `geometry` (0, `false`, `null`, no points) and of `settings` (`null`,
`false`). Everything else is required. Unknown fields and unknown operation names are
errors, so a misspelled field is reported rather than ignored. Writing always produces
every field.

One example of every operation, exactly as serialised (the test
`crates/replica/tests/json.rs` parses this section and compares). Page `p1`, elements
`a`, `b`, `e1`, `group1`, `label1` and layer `1` are assumed to exist where needed.

`CreateElement`, a shape with a chosen ID, and an edge with a generated ID placed
directly in front of `a`:

```json
{"CreateElement":{"page":"p1","id":"a","parent":"1","place":"Top","init":{"kind":"Shape","label":"A","style":"rounded=1;whiteSpace=wrap;html=1;","geometry":{"x":40.0,"y":40.0,"width":120.0,"height":60.0,"relative":false,"offset":null,"source_point":null,"target_point":null,"points":[]},"source":null,"target":null,"visible":true,"connectable":true,"collapsed":false,"properties":[],"passthrough":[]}}}
```

```json
{"CreateElement":{"page":"p1","id":null,"parent":"1","place":{"Above":"a"},"init":{"kind":"Edge","label":"","style":"endArrow=classic;html=1;","geometry":{"x":0.0,"y":0.0,"width":0.0,"height":0.0,"relative":true,"offset":null,"source_point":null,"target_point":{"x":300.0,"y":200.0},"points":[{"x":200.0,"y":70.0}]},"source":"a","target":null,"visible":true,"connectable":true,"collapsed":false,"properties":[["owner","ops"]],"passthrough":[]}}}
```

The same shape with the optional fields left out:

```json
{"CreateElement":{"page":"p1","id":"a","parent":"1","init":{"kind":"Shape","label":"A","style":"rounded=1;whiteSpace=wrap;html=1;","geometry":{"x":40,"y":40,"width":120,"height":60}}}}
```

The others, one per line of an array as `diagrove apply` reads them:

```json
[
{"DeleteElements":{"page":"p1","ids":["a","b"],"include_edges":false}},
{"Move":{"page":"p1","id":"a","to":{"x":200.0,"y":80.0}}},
{"Resize":{"page":"p1","id":"a","to":{"x":200.0,"y":80.0,"width":160.0,"height":90.0}}},
{"Rotate":{"page":"p1","id":"a","degrees":45.0}},
{"SetOffset":{"page":"p1","id":"label1","offset":{"x":0.0,"y":-10.0}}},
{"SetStyle":{"page":"p1","id":"a","key":"fillColor","value":{"Value":"#dae8fc"}}},
{"SetStyle":{"page":"p1","id":"a","key":"ellipse","value":"Token"}},
{"SetStyle":{"page":"p1","id":"a","key":"rounded","value":"Unset"}},
{"ReplaceStyle":{"page":"p1","id":"a","style":"rhombus;whiteSpace=wrap;html=1;"}},
{"SetLabel":{"page":"p1","id":"a","text":"Start"}},
{"SpliceLabel":{"page":"p1","id":"a","at":0,"delete":5,"insert":"Begin"}},
{"Reparent":{"page":"p1","id":"a","parent":"group1","place":"Top","keep_position":true}},
{"Reorder":{"page":"p1","id":"a","place":{"Below":"b"}}},
{"SetTerminal":{"page":"p1","edge":"e1","end":"Target","terminal":"b","point":null}},
{"SetTerminal":{"page":"p1","edge":"e1","end":"Source","terminal":null,"point":{"x":10.0,"y":20.0}}},
{"SetWaypoints":{"page":"p1","edge":"e1","points":[{"x":100.0,"y":50.0},{"x":100.0,"y":150.0}]}},
{"Group":{"page":"p1","ids":["a","b"],"group_id":"group1","style":"group"}},
{"Ungroup":{"page":"p1","id":"group1"}},
{"Detach":{"page":"p1","id":"block1"}},
{"SetFlag":{"page":"p1","id":"a","flag":"Visible","value":false}},
{"SetProperty":{"page":"p1","id":"a","key":"owner","value":"team-a"}},
{"AddLayer":{"page":"p1","id":"layer2","name":"Notes"}},
{"RemoveLayer":{"page":"p1","id":"layer2"}},
{"AddPage":{"key":"p2","name":"Page-2","index":1}},
{"RemovePage":{"page":"p2"}},
{"RenamePage":{"page":"p1","name":"Overview"}},
{"MovePage":{"page":"p1","index":0}},
{"SetPageSettings":{"page":"p1","settings":{"page_width":850.0,"page_height":1100.0,"background":"#ffffff","grid":true,"shadow":false,"math":false}}}
]
```

Notes on meaning that the shapes above do not show: `SetOffset` with `"offset": null`
clears the offset; `SetProperty` with `"value": null` removes the property;
`SetTerminal` with `"terminal": null` disconnects that end; `"id": null` and
`"group_id": null` and `"key": null` ask for a generated ID or key.

### `diagrove apply`

```
diagrove apply <in.drawio> --ops <ops.json> -o <out.drawio> [--page N]
diagrove ops-schema
```

`apply` imports the file, builds a replica from it (peer 1, so generated IDs are the
same on every run: `1-<counter>`), reads `ops.json` as a JSON array of operations,
applies them in order, each through `Replica::apply`, and writes the replica's document
with `diagrove_compat_drawio::export` and the default options.

- Pages. The `page` field of an operation is a page key: the `id` attribute of the
  page's `<diagram>` element (for a page without an ID, or with one an earlier page
  has, a generated key; `diagrove info` prints every page's key). With `--page N`
  (counting from 1, in the input file, before any operation) the `page` field of every
  operation is replaced by the key of that page, whatever it says, so a script can be
  written without knowing the key. `AddPage` has no `page` field and is not affected.
- Refusal. If an operation is refused, nothing is written, the `OpError` is printed on
  standard error as `error: operation <index> (<name>) refused: <message>` with the
  index counted from 0, and the exit status is 2. An unreadable input, malformed JSON
  or an output that cannot be written gives exit status 1. Success is 0.
- An empty array writes a file byte-identical to the input (the exporter's guarantee,
  DC5 in 04-drawio-compat).

`ops-schema` prints a JSON Schema (draft 2020-12) for the operations file, generated
from the same types.

## Undo

Undo and redo are per replica: they revert and re-apply that replica's own steps and
nothing else. A step is one `apply`, one `transact`, or everything between `begin_group`
and `end_group` (a drag is one step). Remote updates never enter the undo stack.

With concurrent edits:

- Undoing a step restores the values that step replaced, but only where the step's value
  is still current. If someone else has since overwritten a value, theirs stays.
- A step with nothing left to revert is skipped and the same call undoes the next step
  that has an effect (library behaviour, Loro `UndoManager`). `undo_depth` drops by more
  than one in that case.
- Undoing a delete brings back the same elements, including edits others made to them
  while they were deleted. Undoing a create removes the element even if others edited it.
- After an undo that revives elements, other replicas see them reappear with one update.

## Invariants

After any sequence of operations on one replica (`Page::validate`):

- Exactly one root per page; every other element has a parent that exists; no cycles.
- Every edge terminal names an existing element.

Across replicas, concurrent edits can break the second: one deletes a shape while another
connects an edge to it. The merged document then has a terminal that names a missing
element. Readers treat it as a free end (`Page::terminal` returns none) and the next
operation on that end repairs it; nothing is silently rewritten on merge, because a
repair made independently on two replicas would itself conflict. Imported files with
dangling or cyclic parents are kept as written (the parent is stored as text, outside
the tree) and export unchanged.

## Schema version (DM4)

`meta.schema` is an integer, currently 1. `Replica::load` refuses a document with a
higher number (`LoadError::SchemaTooNew`) rather than guess. `migrate(snapshot)` runs
the chain of migration functions from the stored version to the current one and returns
a new snapshot. A migration is a set of CRDT writes, so it must be run by exactly one
writer, which will be the server when it opens a stored document (M3); clients load only
current documents. The chain is empty today; a unit test runs a two-step chain.

## What draw.io's model has that this one cannot represent

Nothing a file contains is dropped: whatever the model does not interpret travels in
passthrough and exports byte for byte (467 of 467 corpus files). The limits are on what
can be edited or merged:

- Rich text as structure. A label is its source text. Two people typing in one label
  merge character by character, but formatting is HTML markup inside that text, not
  CRDT marks, so concurrent edits can interleave inside a tag and leave markup the
  author did not intend. Chosen so that untouched labels stay byte-exact; structured
  rich text is M2-8.
- `mxGeometry` attributes other than those listed under Structure, and child XML of a
  cell other than its geometry are preserved but not editable. `alternateBounds` is
  read and swapped on fold, as draw.io does, but has no operation of its own.
- Page and document attributes outside the six page settings (`gridSize`, `guides`,
  `pageScale`, view offset and so on) are preserved but have no operation.
- An element's ID and kind cannot be changed, and its passthrough cannot be edited
  after creation.
- Grouping elements that have different parents (draw.io moves them under the first
  one's parent) is refused; reparent first.
- Edges connected to layers are refused by `SetTerminal`. Edges connected to edges are
  allowed.
- IDs are unique per page only, so a reference to an element needs the page key too.
- Order is a document-wide sequence rather than a child index per parent. Files whose
  cells are not in tree order keep their order exactly, but the scene builder still
  draws in document order, as it did in M1 (see follow-ups in the pull request).
- An edge cannot be connected to itself or to anything inside it (its own labels).

## Decisions

### DM1: CRDT library: Loro

Candidates: Loro 1.21.1, Yrs 0.28.2, Automerge 0.12.0 (all MIT, all pure Rust; versions
checked on crates.io on 2026-12-15). Diamond Types was not spiked: it is a text CRDT
without the map and tree types needed here. Each candidate ran the same workload
(`spikes/crdt/`, 5,002 elements, 10,000 edits, two replicas with 5,000 concurrent edits
each, native release build on Apple silicon; raw results in each `RESULTS.txt`).

| | Loro 1.21.1 | Yrs 0.28.2 | Automerge 0.12.0 |
|---|---|---|---|
| Last release | 2026-12-14 | 2026-11-19 | 2026-09-16 |
| Builds for `wasm32-unknown-unknown` | yes | yes (needs wasm-bindgen glue) | only with its `wasm` feature |
| WASM size added, raw / gzip | 3,298,287 / 1,171,295 | 380,653 / 137,676 | 1,693,381 / 555,494 |
| Tree with moves | yes, cycle-safe | no; parent as a register | no; parent as a register |
| Concurrent reparents forming a cycle | one is dropped | cycle in the document | cycle in the document |
| Move without duplication | yes | no native move | no native move |
| Per-user undo | yes, explicit grouping | yes, grouping by time window only | none in the Rust crate |
| Undo of a delete | same nodes return, remote edits kept | record returns | not applicable |
| Rich text | text with marks | text with attributes | text with marks |
| Snapshot | 1,379,022 B (shallow 1,018,317) | 1,953,992 B (v2 1,425,652) | 199,254 B |
| Load and read all | 30.5 ms | 23.6 ms | 244.7 ms (87.3 hydrated) |
| 10,000 edits | 32.3 ms | 30.0 ms | 419.7 ms |
| Update for those edits | 304,397 B | 198,233 B | 1,535,294 B |
| Merge 2 x 5,000 edits | 66.8 ms | 28.8 ms | 201.0 ms |
| Crates in the dependency tree | 104 | 34 | 39 (one pre-release) |

Loro is chosen. It is the only candidate that gives all three things the model needs and
that are hard to build on top: a tree whose moves cannot form a cycle or duplicate,
undo that revives a deleted subtree as the same nodes, and undo steps with explicit
boundaries. With Yrs or Automerge those would be our own code on top of registers, and
the spike shows the failure directly (a cycle after two concurrent reparents). Yrs is
smaller and merges faster; Automerge has by far the smallest snapshot and is the slowest.

Costs accepted:

- Size. About 1.1 MB gzip added to the WASM bundle before `wasm-opt` (0.93 MB at
  `opt-level = "z"`). This goes to AR3 as the largest single item.
- 104 crates in the tree. Two of them, `imbl` and `imbl-sized-chunks`, are MPL-2.0
  (copyleft per file, not permissive) and `xxhash-rust` is BSL-1.0 (permissive). None
  is on the allow list in `deny.toml`, so `cargo deny check licenses` fails with Loro
  in the tree. Open, for the project owner: allow BSL-1.0 and make a per-crate
  exception for the two MPL-2.0 crates (01-licensing R1 asks for Apache-2.0-compatible
  dependencies, which unmodified MPL-2.0 crates are), or reject it. Yrs and Automerge
  need no exception; if MPL-2.0 is not acceptable, Yrs is the fallback, at the cost of
  writing the tree, move and undo-grouping behaviour ourselves.
- Not verified: the WASM modules were built and measured, not instantiated or run.

### DM2: geometry merges per group of fields

Position (`pos`), size (`size`), waypoints, each free end point, the offset and the
relative flag are separate last-writer-wins registers. One person moving a shape while
another resizes it keeps both. `x` and `y` are one register, as are width and height: a
drag by two people ends at one person's position, not at a mix of one's `x` and the
other's `y`. Waypoints are one register for the same reason.

### DM3: relative geometry and edge labels map one to one

An edge label is a child element of the edge with `relative` geometry (position along
and across the edge) and an `offset`, exactly as draw.io stores it; a shape with
relative geometry (a port, a label on a container) likewise. No separate label list on
the edge: there is nothing to convert in either direction, an edge can have any number
of labels, and each has its own ID, style and merge behaviour. Deleting an edge deletes
its labels because they are its subtree.

### DM4: schema version

See "Schema version" above.

## Measured (2026-12-16)

`cargo run --release -p diagrove-replica --example perf`, Apple silicon, one run. The
document is a generated `.drawio` file of 3,000 shapes and 2,000 edges (5,002 elements,
992,780 bytes), imported, so every element carries its source text in passthrough.

| | |
|---|---|
| Build a replica from the imported document | 53.1 ms |
| Snapshot | 1,423,598 B (shallow 1,107,321 B) |
| Load a snapshot, storage and plain document | 28.5 ms (shallow 30.1 ms) |
| Apply 10,000 operations (70% move, 20% style, 10% label), one undo step each | 49.5 ms, 5.0 us each |
| Updates produced | 9,999, 1,063,079 B, 106 B each |
| Import those updates one by one on a second replica | 75.0 ms |
| Snapshot afterwards | 1,577,343 B (shallow 1,125,305 B) |
| Undo 1,000 steps | 93.0 ms |
| Export the result | 7.1 ms |

The snapshot is larger than the source file because each element's source text is stored
next to its fields (about 0.5 MB of the 1.4 MB here).

Tests (`crates/replica/tests`): 22 operation and concurrency tests; property tests for
validity under random operations, exact undo and redo, grouped undo, convergence of two
or three replicas under delay, reordering and duplication, independence from delivery
order, and undo leaving remote work alone (all pass at the default 128 to 192 cases and
at 6,000 cases each); all 467 files of `corpus/unit`, `feature`, `real` and `judge`
through the replica, a snapshot and a shallow snapshot with equal documents, equal SVG
for all 473 pages, equal PNG for a sample of 59, and an export byte-identical to the
source file; 439 of those files edited, exported and read back with the edits intact.
