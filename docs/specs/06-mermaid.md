# 06 Mermaid

Status: contract for M5, first round (2026-12-24), second round, live blocks (2026-12-25) third round, class, state and ER diagrams (2026-12-26) and fourth round, export of native shapes (2026-12-27)

Covers D9, D10, A1, A9.

## Scope

A Rust implementation of Mermaid parsing and layout. mermaid.js is not executed anywhere.
Mermaid is MIT-licensed; code may be ported under the same header and ledger rules as
01-licensing R2, with its own copyright notice.

Order of diagram types (A1):

1. Flowchart (`graph`, `flowchart`), including subgraphs, node shapes, edge types, styling
   directives, `classDef`.
2. Sequence diagram.
3. Class, state, ER.
4. Later: gantt, pie, mindmap, gitGraph, journey, timeline, quadrant, C4, and the rest.

An unsupported diagram type produces a block showing the source and a clear
"not supported yet" message. It never silently renders something wrong.

## Pipeline

```
source text -> parser -> diagram AST -> layout -> model fragment (shapes, edges, labels)
```

- Output is a fragment of native elements, drawn by the normal renderer. There is no
  separate Mermaid drawing path.
- Layout for graph-like types needs a layered (Sugiyama-style) algorithm equivalent to the
  one Mermaid uses, including compound graphs for subgraphs.
- Layout is deterministic and depends only on source text, options and fonts.

## Contract (M5, first round)

The two builders (flowchart, sequence diagram) and the independent judge (12-evals,
"Mermaid") work from this section. The first round covers parsing and layout of
flowcharts and sequence diagrams, from the command line and the crate `mermaid`. Live
blocks, the source editor, detach and `.drawio` export of live blocks (M5-5 to M5-7)
are the next round.

Decisions taken here: the parsers are written by hand in Rust against the behaviour of
upstream Mermaid, with no ported grammar (MM1); the layered layout is Diagrove's own,
in the crate `layout`, extended with compound graphs for subgraphs (MM2, as 09 AG2);
`%%{init}%%` directives, front matter and themes are read and ignored, while `classDef`,
`class`, `style` and `linkStyle` are honoured (MM3); the reference is upstream Mermaid
**13.0.0**, used only as the oracle of the evals and never shipped or run by Diagrove
(MM4).

### Command line and crate

- `diagrove mermaid <file> --structure` prints the structure (below) as JSON and exits
  0. For a refused source it prints `{"error":{"kind","line","message"}}`, writes
  `<file>: line <n>: <message>` to standard error and exits 2.
- `diagrove mermaid <file> -o <out.drawio>` writes the diagram as a `.drawio` file of
  one page (a root, one layer, the generated elements), which `diagrove export` and
  draw.io open. Both options may be given together. A refused source writes nothing.
- The crate: `diagrove_mermaid::structure(source)` and `render(source, fonts)`; the
  types in `crates/mermaid/src/structure.rs` are the JSON form below.
- The result depends only on the source and the bundled fonts: the same source gives a
  byte-identical file.

### Source

Common to every type: a front matter block (`---` to `---` at the top), `%%{ ... }%%`
directives and `%%` comments are ignored; the first line that remains names the type.
`graph` and `flowchart` are a flowchart, `sequenceDiagram` a sequence diagram. Any
other type upstream has is refused with kind `unsupported`; anything else with kind
`parse`. Line numbers in errors count from 1 in the source as given.

Syntax of a built type that Diagrove does not handle yet is refused with `unsupported`
and the line, never drawn wrongly. In this round that is: Markdown strings
(`` "`text`" ``), the `@{ shape: ... }` form, `click` and `href` actions beyond being
ignored, icons (`fa:`), and in sequence diagrams `create`, `destroy`, `link`, `links`
and `properties`. A `click` line is read and ignored.

### Structure: flowchart

```json
{"type":"flowchart","direction":"TB"|"BT"|"LR"|"RL",
 "nodes":[{"id":"a","label":"Text","shape":"rect","classes":["x"],"style":{"fill":"#f9f"}}],
 "edges":[{"from":"a","to":"b","label":"yes"|null,"line":"normal"|"thick"|"dotted"|"invisible",
           "start":"none"|"arrow"|"circle"|"cross","end":"none"|"arrow"|"circle"|"cross",
           "length":1,"style":{}}],
 "subgraphs":[{"id":"s1","title":"Title","direction":null|"TB"|"BT"|"LR"|"RL",
               "nodes":["a"],"subgraphs":["s2"]}]}
```

- `direction`: `TD` is `TB`; a header without a direction is `TB`.
- `nodes` in order of first appearance. `label` is the node's text, the id when it has
  none; a later statement that gives the node text or a shape replaces the earlier one.
  `shape` is one of `rect` (`a`, `a[t]`), `round` (`a(t)`), `stadium` (`a([t])`),
  `subroutine` (`a[[t]]`), `cylinder` (`a[(t)]`), `circle` (`a((t))`), `double_circle`
  (`a(((t)))`), `asymmetric` (`a>t]`), `diamond` (`a{t}`), `hexagon` (`a{{t}}`),
  `lean_right` (`a[/t/]`), `lean_left` (`a[\t\]`), `trapezoid` (`a[/t\]`),
  `inv_trapezoid` (`a[\t/]`).
- Text: quotes around a text are removed; `<br>`, `<br/>` and `<br />` become `\n`;
  entity codes (`#35;`, `#quot;`) are decoded; other markup stays as written.
- `edges` in source order. A chain `a --> b --> c` is two edges; `a & b --> c & d` is
  four, in the order a-c, a-d, b-c, b-d. `line` and the ends follow the link:
  `-->` normal with an arrow end, `---` normal with none, `-.->` and `-.-` dotted,
  `==>` and `===` thick, `~~~` invisible, `--o` and `--x` circle and cross ends, and a
  leading `<`, `o` or `x` sets `start` (`<-->`, `o--o`, `x--x`). `label` is the text of
  `-->|t|` or `-- t -->`. `length` is 1 for the shortest form and one more for each
  extra `-`, `=` or `.`. An end may name a subgraph.
- `style` holds resolved properties by name, values as written and trimmed: for a node
  `classDef default`, then its classes in order (`class a,b x`, `a:::x`), then
  `style a ...`; for an edge `linkStyle default`, then `linkStyle <index>`.
- `subgraphs` in the order of their `subgraph` keywords. `id` is the id given
  (`subgraph id [Title]`), else the title when it is a single word, else `subGraph<n>`
  with n counting such subgraphs from 0. `title` is the bracketed title, else the id.
  `nodes` are the nodes that first appear inside it (a node belongs to the innermost
  subgraph where it first appears), `subgraphs` the ones directly inside.

### Structure: sequence diagram

```json
{"type":"sequence",
 "participants":[{"id":"A","label":"Alice","kind":"participant"|"actor"}],
 "boxes":[{"label":"Team"|null,"color":"Aqua"|null,"participants":["A","B"]}],
 "autonumber":false,
 "items":[
  {"message":{"from":"A","to":"B","text":"hi","line":"solid"|"dotted",
              "head":"none"|"arrow"|"cross"|"open"|"both","activate":false,"deactivate":false}},
  {"note":{"placement":"left"|"right"|"over","participants":["A"],"text":"t"}},
  {"activate":"A"}, {"deactivate":"A"},
  {"block":{"kind":"loop"|"alt"|"opt"|"par"|"critical"|"break"|"rect",
            "sections":[{"label":"t","items":[]}]}}]}
```

- `participants` in order of declaration (`participant`, `actor`) or first mention in a
  message or note. `label` is the alias after `as`, else the id.
- Messages: `->` solid without a head, `-->` dotted without, `->>` and `-->>` an arrow,
  `-x` and `--x` a cross, `-)` and `--)` open, `<<->>` and `<<-->>` both. `+` before the
  receiver sets `activate`, `-` sets `deactivate`. `text` is what follows the colon,
  trimmed, with `<br>` forms as `\n`.
- A block has one section, or one more for each `else` (alt), `and` (par) or `option`
  (critical); a section's `label` is the text after its keyword, empty without one. For
  `rect` the label is the colour. Blocks nest.
- `boxes`: `box [colour] [label] ... end` around participant declarations; a first
  word that is a CSS colour name, `rgb(...)`, `rgba(...)` or `transparent` is the
  colour.

### Roles

Every generated element carries the property `mermaid` (a draw.io `object` attribute)
with its role, so that a reader of the file can tell what is what:

| Role | Element |
|---|---|
| `node:<id>` | the shape of a flowchart node; its label is the node's `label` |
| `edge:<index>` | the edge at that index of `edges`, connected to the shapes of its ends; its label is the edge's `label` |
| `subgraph:<id>` | the container of a subgraph; its nodes and subgraphs are its children; its label is the title |
| `participant:<id>` | the participant's box (or figure) at the top |
| `participant-end:<id>` | its copy at the bottom |
| `lifeline:<id>` | the participant's vertical line |
| `message:<index>` | a message, counted from 0 in document order through the blocks; its label is the text (with autonumber, how the number is shown is not fixed) |
| `note:<index>` | a note, counted the same way |
| `block:<index>` | the frame of a block, counted in order of their opening |
| `box:<index>` | the box around participants |
| `activation:<index>` | an activation bar, in order of activation |

Other generated elements (a block's section dividers and labels, numbers) carry the
role `part:<owner role>`.

### Layout

What a result guarantees, judged on the written file (positions are `bounds` as in 09):

Flowchart:

- No two node shapes overlap, and a node does not overlap a subgraph it is not in. A
  subgraph's box contains the boxes of everything inside it, and two subgraphs overlap
  only when one is inside the other.
- An edge whose ends are not on a common cycle points in the diagram's direction: for
  `TB` the target's top is below the source's bottom, and likewise for the others. A
  subgraph with its own `direction` whose members have no edge to anything outside it
  lays its members out in that direction; otherwise the diagram's direction governs.
- A longer link is at least as long: an edge of `length` n spans at least n rank gaps,
  so its ends are no closer than those of the closest length-1 edge in the same
  direction.
- A node is at least as large as its label needs; a `circle` and a `double_circle` are
  as wide as tall.
- Shapes map to draw.io styles so the file reads the same in draw.io: `diamond` is
  `rhombus`, `circle` `ellipse`, `double_circle` `ellipse;shape=doubleEllipse`,
  `cylinder` `shape=cylinder3`, `hexagon` `shape=hexagon`, `lean_right`
  `shape=parallelogram`, `trapezoid` `shape=trapezoid`, `subroutine` `shape=process`,
  `round` `rounded=1`, `stadium` `rounded=1` with `arcSize=50`; the rest are the
  builder's choice. A dotted edge has `dashed=1`, a thick one a larger `strokeWidth`
  than a normal one, an invisible one is not drawn; ends are `endArrow` and
  `startArrow` of `classic` (or `block`), `oval`, `cross` or `none`. `fill`, `stroke`,
  `stroke-width`, `color` and `stroke-dasharray` in `style` set `fillColor`,
  `strokeColor`, `strokeWidth`, `fontColor` and `dashed`.

Sequence diagram:

- Participant boxes stand in the order of `participants` from left to right with
  their tops aligned, and do not overlap; each lifeline is vertical, centred under its
  box, and reaches from the box to its `participant-end`.
- Messages run top to bottom in document order: each is strictly below the one before.
  A message is horizontal and runs from the sender's lifeline to the receiver's (within
  12 of each, for activation bars); a message to oneself stays on the right of its
  lifeline.
- A note `over` spans the lifelines of its participants; `left` and `right` notes lie
  wholly on that side of the lifeline. Notes take their place in the vertical order
  with the messages.
- A block's frame contains every message and note inside it and the frames of blocks
  nested in it; a box contains its participants' boxes.

### Bad source

No source makes the parser panic, loop or use memory out of proportion (a source of
1 MB is answered within 5 s). An error names the line of the first thing that is wrong.

### Settled at integration (2026-12-24)

Readings fixed when the two builders and the judge first met; their pull requests list
the questions.

- **The contract over upstream.** Where upstream 13.0.0 lists things differently, the
  wording above stands and the expected structures follow it: subgraphs in keyword
  order (upstream: in the order they end), a node only in the innermost subgraph of its
  first appearance in the whole source (upstream: in every subgraph that mentions it),
  members in source order (upstream: the last group of a statement first),
  `subGraph<n>` counting only the generated ids, an edge to a subgraph adding no node,
  text with `\n` and decoded entities, no `clickable` class, and `style` holding only
  what the source wrote. A quoted one-word subgraph title is also the id.
- **Refusals beyond grammar** are `parse` errors: `deactivate` of a participant that is
  not active, `linkStyle` with an index past the last edge, an unknown direction, a
  `click` with nothing after it. An unclosed block or front matter may name the line
  that opens it or the last line.
- **Not built yet**, refused as `unsupported` besides the list above: edge ids, the
  `(-text-)` ellipse, `par_over`, `details`, a participant's `@{ ... }` settings. A
  source that expands to more than 500,000 edges or nests deeper than 64 (blocks) or
  100 (subgraphs) is refused too; the 5 s rule is for sources that stay under those.
- **Other types.** The types refused as `unsupported` are those upstream 13.0.0
  detects; the list is in `crates/mermaid/src/source.rs`.
- **Flowchart file.** An edge that ends at a subgraph is ranked against the subgraph's
  whole box and may run against the direction when other edges cross the subgraph. An
  invisible edge is an element with `strokeColor=none`, or absent. An arrow end is
  `classic` or `block`.
- **Sequence file.** Messages and lifelines are unconnected edges with their own end
  points. An actor's `participant:<id>` is a borderless box holding the name, with the
  figure as a `part:` inside it. With autonumber the number is a `part:` of the
  message and the message's label stays the text; numbers count from 1 (a start or step
  given to `autonumber` is read and not yet used). `title` is read and not drawn. Text
  is not wrapped. A note takes its place between the message before it and the one
  after.
- **Labels** are written as plain text, or as HTML that reads as that text.

## Contract (M5, second round): live blocks

The builders (core, editor) and the independent judge (12-evals, M4) work from this
section. It covers M5-5 to M5-7: the live block, its source editor, detach, and its
`.drawio` form.

Decisions taken here: a live block is one shape in the document, and its generated
shapes are derived whenever the page is drawn or written to a file, never stored in
the document (so the document, the sync protocol and the agent API see one element,
and two people editing one source cannot leave shapes that disagree with it); the
source is the block's label, which is already collaborative text; a `.drawio` file
holds the block with its generated shapes, so draw.io opens it as a group of shapes,
and reading the file gives the block back; a block is drawn scaled to fit its box.

### The block

- A live block is a shape whose property `mermaid` is `block`. Its label is the
  Mermaid source, always plain text whatever its style says. It is created, moved,
  resized, restyled, connected to and deleted with the ordinary operations, and its
  source is edited with `SetLabel` and `SpliceLabel`. No operation checks the source.
- A block has no generated elements in the document. Elements a writer puts under it
  are ordinary children and are drawn above its diagram.
- The block's own shape is drawn from its style as any shape is, without a label. The
  editor creates blocks with the style `fillColor=none;strokeColor=none;`.
- Edges connect to the block as to any shape.

### Expansion

`diagrove_mermaid::live::expand(page)` gives the page with each block's generated
elements under it. It depends only on the page and the bundled fonts.

- **Natural diagram**: `diagrove_mermaid::render(source)` as in the first round. Its
  natural box is the union of the `bounds` (09) of its generated elements.
- **Fit**: with the block's box `w` by `h` and the natural box `nw` by `nh`, the scale
  is `s = min(w / nw, h / nh)`, or 1 when any of the four is not positive. Each
  generated element's geometry (box, waypoints, free ends, label offsets) is its
  natural geometry scaled by `s` and placed so that the scaled natural box is centred
  in the block's box; every generated element's `fontSize` is its natural font size
  times `s`. Nothing else is scaled.
- **Tree**: the generated elements that are at the top of the natural diagram are
  children of the block; the others keep their natural parents (a subgraph's nodes
  under its container). Geometry is relative to the parent as in any `.drawio` file.
  Generated children come before the block's ordinary children, in the natural
  diagram's order.
- **Roles**: each generated element carries the property `mermaid` with its role, as
  in "Roles".
- **IDs**: unique in the page and the same for the same page; otherwise not fixed.
- **Refused source**: a source that `render` refuses, or that is longer than 100,000
  bytes (refused with the kind `unsupported` and the message `source too long`), gives
  one generated element of role `error`: a shape filling the block's box whose label
  is plain text and begins `line <n>: <message>` followed by a line break and the
  source's first 2,000 characters (for a source that is too long, line 1).
- A block that is not visible, or inside a collapsed container, expands as any other.
- Expansion never fails and never panics; a page with 100 blocks of 100,000 bytes each
  expands within 30 s, and a page without blocks costs a scan of its elements.

`diagrove_scene::build` draws `expand(page)`, so every picture of a page (editor,
viewer, image export, the agent API's image routes) shows the diagram.

### File form

`diagrove_compat_drawio::export` writes every block in its file form, and `import`
reads the file form back:

- The file form is the expansion, with the source moved out of the label: the block's
  label is empty and it carries the attribute `mermaid-source` with the source,
  immediately after its `mermaid` attribute.
- Reading: an element whose `mermaid` is `block` and that has a `mermaid-source`
  attribute becomes the block: its label is that attribute's value, the attribute is
  removed, and every descendant that carries a `mermaid` property is dropped with
  everything below it. An edge outside the block whose end was a dropped element is
  connected to the block instead. A block without `mermaid-source` is already a block
  and is read as it is.
- So `import(export(d))` is `d`, and `export(import(f))` is `f` for a file Diagrove
  wrote. Changes made to the generated shapes in another editor are not kept; the
  amendment to the round-trip rule of 04 is that the generated elements of a live
  block are outside it.
- The first round's `diagrove mermaid <file> -o` is unchanged: its page holds the
  generated elements without a block. `diagrove mermaid <file> --block -o <out.drawio>`
  writes instead a page with a root, one layer and one live block at 0,0 with its
  natural size, the editor's style and the ID `block`.

### Detach

The operation `{"Detach":{"page":…,"id":…}}` turns a block into ordinary elements: the
block stays, with the same ID, geometry, style and edges, its label empty and its
`mermaid` property removed, and its expansion's generated elements become real
children of it, with the IDs, geometry, styles, labels and roles the expansion gives.
It is one operation in `diagrove apply`, the agent API's batch and the editor, and is
refused (`Invalid`) when the element is not a live block or its source is refused.
After a detach, exporting the page gives the same pictures as before it, and the file
differs from the block's file form only in the block's two attributes.

### Editor

- **Insert**: "Mermaid diagram" in the Insert menu and the shape panel adds a block
  with the source `flowchart TD\n    A[Start] --> B[End]` at its natural size in the
  middle of the view, selects it and opens the source panel.
- **Canvas**: a block is one element: it is selected, moved, resized (keeping its
  aspect unless Shift is held), connected, copied, pasted, duplicated, grouped,
  ordered and deleted as a shape. Its generated shapes cannot be selected, and
  double-click opens the source panel instead of a label editor.
- **Source panel**: a panel beside the canvas with a plain multi-line editor
  (monospace, Tab inserts four spaces), the block's diagram type, and the message of
  the first error. Each keystroke is one `SpliceLabel`, so two people typing in one
  source merge as in a label; a remote change moves the caret as in a label editor.
  Typing in the panel undoes as label typing does. The panel closes on Escape, on its
  close button, and when the block is deselected or deleted.
- **Last good diagram**: while a block's source is refused, each editor draws the
  diagram of the last source it saw that was not refused, in the block's box, and
  marks the block with an error badge; with no such source (a document opened with a
  refused source) it draws the expansion's error element. What a file or another
  client gets is always the expansion of the current source.
- **Size**: when the person's own edit changes the natural size, the editor resizes
  the block to the new natural size times the scale it had, keeping its top-left
  corner, in the same undo step as the keystroke. Remote edits resize nothing.
- **Detach**: "Detach to shapes" in the block's context menu and the Arrange menu
  applies `Detach` to each selected block and keeps the former blocks selected; one
  undo restores the blocks. It is disabled while a selected
  block's source is refused.
- **Source file**: "Save source" in the source panel downloads the source, exactly, as
  `<page name>.mmd`.
- **Read-only** documents (a viewer, a view link, an old version): the panel opens
  with the editor disabled and no detach.
- `window.diagrove.state()` gains `mermaid`: `{block, open, error}` with the ID of the
  block whose panel is open (or `null`), whether the panel is open, and the error
  message shown (or `null`), so the browser tests can read it.

### What other parts see

- The replica, the sync protocol and saved versions hold blocks as one element each;
  a saved version's file holds the file form.
- The agent API lists a block as a shape with `mermaid` in its properties and the
  source as its label; an agent makes one with `CreateElement` and edits it with
  `SetLabel` or `SpliceLabel`. The image routes show the diagram.
- The viewer draws blocks through the scene.

### Settled at integration (2026-12-25)

Readings fixed when the judge first met the builders' work (6371 of 6647, then 6647 of
6647 after two fixes on each side):

- **Natural font size**: an element whose natural style has no `fontSize` has the size
  the renderer draws it with: 12 for a shape, 11 for an edge.
- **Order in a file**: every generated element stands directly before what is under
  it, siblings in the natural diagram's order, so a detached block's file is the file
  form without the two attributes.
- **Error label**: exactly `line <n>: <message>`, a line break and the source's first
  2,000 characters; nothing follows.
- `diagrove mermaid --block` writes the file form.
- A relative geometry's width, height and `offset` are scaled; "nothing else is
  scaled" means that, apart from `fontSize`, a generated element's style, label, flags
  and properties are the natural element's.
- A shape given `mermaid` = `block` by `SetProperty` is a block. A block on a hidden
  layer expands.
- A refused `Detach` in `diagrove apply` exits 2, writes nothing and names the
  operation; so does a `Detach` of an ID that is not in the page.
- An image export that refuses a picture over its size limit, with a message and a
  non-zero exit, has not crashed.
- The 30 s limit is judged on `diagrove convert` of the whole page.

## Contract (M5, third round): class, state and ER diagrams

The builders (class and ER; state) and the independent judge (12-evals, "Mermaid",
M1 to M4 extended) work from this section. Everything in the first round's "Command
line and crate", "Source", "Bad source" and the label rules holds for the three new
types unless this section says otherwise, and a live block (second round) holds any of
them with no further rule: its expansion, file form and detach follow from `render`.

`classDiagram` and `classDiagram-v2` are a class diagram, `stateDiagram` and
`stateDiagram-v2` a state diagram, `erDiagram` an ER diagram. The layered layout is the
one flowcharts use (`graphlayout::compound`).

Common to the three:

- `direction TB|BT|LR|RL` as a statement at the top level sets `direction`; `TD` is
  `TB`; without one it is `TB`. The last one wins.
- `classDef name props`, `class a,b name` (state and ER; in a class diagram the word
  is `cssClass "a,b" name`), `id:::name` where an id is written, and `style id props`
  are honoured as in a flowchart: `classes` in the order given, `style` resolved from
  `classDef default`, the classes in order, then `style`.
- Text: quotes around a text are removed, `<br>` forms become `\n`, entity codes are
  decoded.
- `click`, `link`, `callback`, `accTitle`, `accDescr` (also in its `{ ... }` form) and
  `title` lines are read and ignored.
- Refused as `unsupported`, with the line: Markdown strings, the `@{ ... }` form, and
  what each type lists below. Nesting deeper than 64 is refused.

### Structure: class diagram

```json
{"type":"class","direction":"TB",
 "classes":[{"id":"Animal","label":"Animal","annotations":["interface"],
             "members":[{"kind":"attribute"|"method","visibility":"+"|"-"|"#"|"~"|null,
                         "text":"int age","classifier":"abstract"|"static"|null}],
             "namespace":"Zoo"|null,"classes":[],"style":{}}],
 "relations":[{"from":"Animal","to":"Duck","line":"solid"|"dotted",
               "from_end":"none"|"extension"|"composition"|"aggregation"|"dependency"|"lollipop",
               "to_end":"none"|"extension"|"composition"|"aggregation"|"dependency"|"lollipop",
               "from_cardinality":"1"|null,"to_cardinality":"*"|null,"label":"eats"|null}],
 "namespaces":[{"id":"Zoo","classes":["Animal"]}],
 "notes":[{"for":"Animal"|null,"text":"t"}]}
```

- `classes` in order of first appearance: a `class` statement, an end of a relation, a
  member statement (`Animal : +int age`), an annotation line or a `note for`.
- `id` is the name as written without its generic part; `label` is the text of
  `class Animal["Text"]`, else the name with a generic part `~T~` written as `<T>`
  (`class List~int~` has id `List` and label `List<int>`; nested generics likewise).
- `members` in source order, from `Name : text` lines and from the lines of a
  `class Name { ... }` body. A member whose text has a `(` is a `method`, otherwise an
  `attribute`. A first character `+`, `-`, `#` or `~` is the `visibility` and is left
  out of `text`; a last character `*` (after the `)` of a method or at the end) is
  `abstract`, `$` is `static`, and is left out too. In `text`, `~T~` is written `<T>`,
  and the text is trimmed.
- `annotations` in order: `<<interface>>` on a line of the body, or the line
  `<<interface>> Name`; the text between the marks, trimmed.
- `relations` in source order. The two ends are read from the link: `<|` or `|>` is
  `extension`, `*` `composition`, `o` `aggregation`, `<` or `>` `dependency`, `()`
  `lollipop`, nothing `none`; `--` is `solid` and `..` `dotted`. So `A <|-- B` has
  `from_end` `extension`, `A --> B` has `to_end` `dependency`, `A ..|> B` is dotted
  with `to_end` `extension`, and both ends may carry one (`A <|--|> B`). A quoted text
  next to an end is that end's cardinality (`A "1" --> "*" B`); the text after `:` is
  the `label`.
- `namespaces` in order of their keywords: `namespace Zoo { ... }` holding `class`
  statements; a class's `namespace` is the one it was declared in. A relation is not
  written inside a namespace.
- `notes` in source order: `note "text"` has `for` null, `note for Animal "text"` names
  the class.
- Refused as `unsupported`: a namespace inside a namespace, names in backticks.

### Structure: state diagram

```json
{"type":"state","direction":"TB",
 "states":[{"id":"Idle","label":"Idle","descriptions":[],
            "kind":"state"|"start"|"end"|"choice"|"fork"|"join"|"composite",
            "parent":"Active"|null,"classes":[],"style":{}}],
 "transitions":[{"from":"Idle","to":"Active","label":"go"|null}],
 "notes":[{"state":"Idle","placement":"left"|"right","text":"t"}]}
```

- `states` in order of first appearance: a `state` statement, an end of a transition,
  a description line (`Idle : text`) or a note.
- `[*]` as the source of a transition is the start state of the composite the
  transition is written in, as its target the end state: ids `root_start` and
  `root_end` at the top level, `<composite id>_start` and `<composite id>_end` inside a
  composite; `label` is empty.
- `kind`: `state Name <<choice>>`, `<<fork>>` and `<<join>>` set it; a state with a
  `state Name { ... }` body is `composite`; otherwise `state`.
- `label` is the text of `state "Text" as Name`; else, when the state has exactly one
  description line, that line's text; else the id. `descriptions` holds the texts of
  the description lines in order, except one used as the label.
- `parent` is the composite in whose body the state first appears, null at the top
  level. Composites nest.
- `transitions` in source order through the bodies: `a --> b` and `a --> b : text`.
- `notes` in source order: `note left of Name : text`, `note right of Name : text`,
  and the block form `note right of Name` ... `end note`, whose lines are joined with
  `\n`.
- `hide empty description` and `scale` lines are read and ignored. A `direction`
  inside a composite is read and not used.
- Refused as `unsupported`: concurrent regions (a `--` line in a composite).

### Structure: ER diagram

```json
{"type":"er","direction":"TB",
 "entities":[{"id":"CUSTOMER","label":"Customer",
              "attributes":[{"type":"string","name":"id","keys":["PK"],"comment":"t"|null}],
              "classes":[],"style":{}}],
 "relationships":[{"from":"CUSTOMER","to":"ORDER",
                   "from_cardinality":"exactly_one"|"zero_or_one"|"one_or_more"|"zero_or_more",
                   "to_cardinality":"exactly_one"|"zero_or_one"|"one_or_more"|"zero_or_more",
                   "identifying":true,"label":"places"|null}]}
```

- `entities` in order of first appearance: an entity statement (`CUSTOMER`,
  `CUSTOMER { ... }`) or an end of a relationship. `label` is the text of
  `CUSTOMER["Text"]`, else the id. A quoted name (`"Customer Account"`) is an id with
  spaces.
- `attributes` in source order from the body, one a line: a type, a name, then keys
  (`PK`, `FK`, `UK`, separated by commas) and a quoted comment, both optional. A second
  body for the same entity adds to the first.
- `relationships` in source order: `A <left><line><right> B : label`. Beside `A`, `||`
  is `exactly_one`, `|o` `zero_or_one`, `}|` `one_or_more`, `}o` `zero_or_more`; beside
  `B`, `||`, `o|`, `|{` and `o{` in the same order. `--` is identifying, `..` is not.
  `from_cardinality` is the mark beside `from`. The label may be quoted; without one,
  or with `""`, it is null.
- Refused as `unsupported`: cardinalities and lines written as words (`one or more`,
  `only one`, `1+`, `many(0)`, `to`, `optionally to` and the like).

### Roles (third round)

| Role | Element |
|---|---|
| `class:<id>` | the box of a class, a container; its label is the annotations, each as `«text»` on a line of its own, then the class's `label` |
| `member:<class id>:<index>` | a member, a child of its class's box; its label is the visibility (when it has one) followed by `text` |
| `relation:<index>` | a relation, connected to the boxes of its ends; its label is the relation's `label` |
| `namespace:<id>` | the container of a namespace; its classes are its children; its label is the id |
| `note:<index>` | a note (class and state diagrams), counted in `notes` |
| `state:<id>` | a state; a composite is a container whose states are its children; its label is the state's `label` |
| `transition:<index>` | a transition, connected to the shapes of its ends; its label is the transition's `label` |
| `entity:<id>` | the box of an entity, a container; its label is the entity's `label` |
| `attribute:<entity id>:<index>` | an attribute, a child of its entity's box; its label is the type, the name, the keys joined by `,` and the comment, separated by single spaces, leaving out what is absent |
| `relationship:<index>` | a relationship, connected to the boxes of its ends; its label is the relationship's `label` |

Everything else generated (the line between attributes and methods, a cardinality's
text, the line from a note to its class or state, a state's descriptions) carries
`part:<owner role>`.

### Layout (third round)

Judged on the written file, as in the first round.

All three:

- No two boxes of classes, states, entities, namespaces or notes overlap, unless one
  contains the other. A namespace's box contains its classes, a composite's box its
  states, and two containers overlap only when one is inside the other.
- A relation, transition or relationship whose ends are not on a common cycle points
  in the diagram's direction, as a flowchart's edge does: for `TB` the top of `to` is
  below the bottom of `from`.
- A box is at least as wide as its label and as each of its members or attributes
  needs.

Class diagram:

- The members lie inside their class's box below its label, in the order attributes
  then methods, each group in source order, one below the other without overlapping.
- The box reads as a class in draw.io: a `swimlane` whose members are its children.
  An `abstract` member is italic (`fontStyle` bit 2), a `static` one underlined (bit 4).
- Ends: `extension` is `block` with fill off (`endFill=0` or `startFill=0`),
  `composition` `diamondThin` or `diamond` with fill on, `aggregation` the same with
  fill off, `dependency` `open`, `lollipop` `oval` with fill off, `none` `none`; the
  `from` end is `startArrow`, the `to` end `endArrow`. A dotted line has `dashed=1`.
- A note for a class lies outside every class box and is joined to its class by a
  `part:note:<index>` edge.

State diagram:

- A `start` state is a filled `ellipse` as wide as tall; an `end` state is as wide as
  tall and drawn as a ring around a filled circle (`ellipse;shape=endState` or two
  ellipses); a `choice` is a `rhombus`; a `fork` and a `join` are filled bars at least
  four times as long as thick, lying across the diagram's direction (wide for `TB` and
  `BT`); a `state` is `rounded=1`.
- A note lies wholly on its side of its state (`left`: its right edge is left of the
  state's left edge) and does not overlap any state.

ER diagram:

- The attributes lie inside their entity's box below its label, in source order, one
  below the other without overlapping.
- Ends, `startArrow` beside `from` and `endArrow` beside `to`: `exactly_one` is
  `ERmandOne`, `zero_or_one` `ERzeroToOne`, `one_or_more` `ERoneToMany`, `zero_or_more`
  `ERzeroToMany`. A relationship that is not identifying has `dashed=1`.

### Settled before integration (2026-12-26)

- **What scales in a live block.** A class or an entity is a `swimlane` whose title
  band is `startSize` high, and its rows are placed by `spacing` values, so a block
  that scaled only geometry and `fontSize` drew the band over the first row. Besides
  `fontSize`, a generated element's `startSize`, `spacing`, `spacingTop`,
  `spacingBottom`, `spacingLeft` and `spacingRight` are multiplied by `s` when its
  natural style has them. A key the natural style lacks is not added. This amends
  "nothing else is scaled" of the second round for every diagram type; stroke widths
  and arrow sizes still do not scale (MM6).

### Settled at integration (2026-12-26)

Readings fixed when the builders and the judge met; their pull requests (#40, #41,
#42) list the rest.

- **A state's descriptions** are shown by `part:state:<id>` elements, one for each
  description or one whose label holds them one per line; each description is a whole
  line, in the order of `descriptions`. A composite shows its descriptions too, inside
  its box and clear of its states.
- **Quotes.** A text that opens a quote and does not close it is a `parse` error on
  its line, and so is text after a closed quoted label. A class member is taken as
  written, quotes included.
- **Cardinalities** of a class relation are `part:relation:<index>` text elements of
  their own.
- **Bars and marks.** A fork and a join are exempt from the width-of-label rule; a
  choice, fork or join carries its id as a label that is not drawn. An end state is
  `shape=endState` or holds a filled `part:` ellipse.
- **Names.** `direction TD`, `title` and `click` follow this contract in state and ER
  diagrams, where upstream reads them as names. `cssClass`, `class` and `style` apply
  to a class, state or entity that exists and never create one.
- **Nesting** deeper than 64 means composites in a state diagram and generic parts in
  a class diagram; the 65th is refused on its line.
- **Not judged:** how `style` and `classes` show in the written file for the three
  types. Eighteen sources stand on this contract alone because upstream 13.0.0 reads
  them differently (`corpus/judge/mermaid/contract-only.json`).

## Contract (M5, fourth round): export of native shapes

The builders and the independent judge (12-evals, "Mermaid", M5) work from this
section. It covers M5-9: a page of ordinary shapes written as a Mermaid flowchart
source that keeps the nodes, edges, texts and containment and drops positions, sizes
and styling (A9, "export structure"). The other direction is the first round.

### Command line and crate

- `diagrove to-mermaid <file> [--page <n>] [-o <out.mmd>]` writes the source for page
  `n` of a `.drawio` file (pages count from 1; the default is 1) to the file given, or
  to standard output without `-o`, and exits 0.
- For each edge left out (below) it writes one line `left out edge <id>` to standard
  error, in document order, with the edge's ID in the file. Standard error has nothing
  else on success.
- A file that cannot be read, or a page that does not exist: a message on standard
  error, exit status 1, nothing on standard output and no file written.
- The crate: `diagrove_mermaid::export::flowchart(page)` gives the source and the IDs
  of the edges left out.
- The source depends only on the page: the same page gives the same bytes. It is
  UTF-8, its lines end with `\n`, the last one too, and no line has trailing spaces.

### What is exported

"Document order" is the order of the elements in the file. Visibility, layers being
hidden or locked, and collapsed state change nothing.

- A **label shape** is a shape whose parent is an edge. It is not a node; its text
  belongs to that edge.
- A **group** is a shape, not a label shape, with at least one child that is a shape.
- A **node** is every other shape: any shape that is neither a label shape nor a
  group. A shape whose only children are edges is a node. A live block is a node with
  no text (its source is not exported here).
- An **edge** is exported when its source and its target each name a node or a group
  of the page. Any other edge (an end not attached, or attached to an edge or to a
  label shape) is left out.
- The root and the layers are not exported; the children of every layer are the top
  level, layers in document order.

### IDs

Nodes are named `n1`, `n2`, ... in document order, counting nodes only; groups `g1`,
`g2`, ... in document order, counting groups only. The IDs of the file are not used.

### Text

The text of an element is found from its label:

1. When its style has `html=1`: every `<br>` (also `<br/>`, `<br />`) is a line break;
   the end of a `div`, `p`, `li`, `tr` or `h1` to `h6` element is a line break; all
   other tags are removed, with the content of `style` and `script` elements; then the
   references `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&nbsp;` (a space) and the
   numeric forms `&#NN;` and `&#xHH;` are decoded. Otherwise the label is taken as it
   is.
2. Control characters other than the line break are removed (a tab is a space). Each
   line loses the spaces at its ends, runs of spaces inside it become one space, and
   empty lines are dropped.

A node or group whose text is empty has its own new ID as its text (`n3`, `g1`).

The text of an edge is its own text followed by the texts of its label shapes in
document order, the non-empty ones joined by a line break. An edge with no text has no
label.

A text is written between double quotes, with `#` as `#35;`, `"` as `#34;`, `<` as
`#60;`, `>` as `#62;`, `|` as `#124;`, `&` as `#38;`, a backtick as `#96;`, and a
line break as `<br/>`. Nothing else is changed.

### The source

```
flowchart TB
  n1["Start"]
  subgraph g1 ["Checks"]
    n2{"Valid?"}
    subgraph g2 ["g2"]
      n3(("n3"))
    end
  end
  n1 --> n2
  n2 -.->|"no<br/>retry"| n3
```

- The first line is `flowchart TB`, always.
- Then the top level, depth first: the children of each layer in document order. A
  node is one line: its ID, then its text in the brackets of its shape. A group is
  `subgraph <id> ["<text>"]`, its children that are nodes or groups in document order,
  and `end`. Each level inside a group is indented two more spaces; the top level has
  two.
- Then the exported edges, in document order, each on one line with two spaces of
  indentation, whatever their parent: `<from> <link> <to>`, or
  `<from> <link>|"<text>"| <to>` with a label.
- A page with no nodes, groups or edges gives the first line alone.

Node shape, by the element's style, the first rule that matches:

| Style | Written | Mermaid shape |
|---|---|---|
| the token `rhombus`, or `shape=rhombus` | `n{"t"}` | diamond |
| `shape=doubleEllipse` | `n((("t")))` | double circle |
| the token `ellipse`, or `shape=ellipse` | `n(("t"))` | circle |
| `shape=hexagon` | `n{{"t"}}` | hexagon |
| `shape=cylinder`, `cylinder3` or `datastore` | `n[("t")]` | cylinder |
| `shape=process` | `n[["t"]]` | subroutine |
| `shape=parallelogram` | `n[/"t"/]` | lean right |
| `shape=trapezoid` | `n[/"t"\]` | trapezoid |
| `rounded=1` | `n("t")` | round |
| anything else | `n["t"]` | rect |

Links, by the edge's style:

- The line is dotted when `dashed=1`, normal otherwise. Stroke width is not looked at.
- The mark at the end follows `endArrow`: `none` is no mark; `oval`, `circle` and
  their thin forms (`ovalThin`, `circleThin`) are a circle; `cross` is a cross;
  anything else, and no `endArrow` at all, is an arrow. The mark at the start follows
  `startArrow` in the same way, except that no `startArrow` at all is no mark.
- An edge with a mark at its start and none at its end is written the other way
  round, from its target to its source, with that mark at the end.
- An edge with marks of two different kinds at its ends (an arrow and a circle, say)
  is written with its end mark alone, as if it had no mark at its start: upstream
  Mermaid reads a start mark only when it is of the end's kind.
- The link is written as Mermaid writes it, with one space on each side:

| Start | End | Normal | Dotted |
|---|---|---|---|
| none | none | `---` | `-.-` |
| none | arrow, circle, cross | `-->`, `--o`, `--x` | `-.->`, `-.-o`, `-.-x` |
| the same kind as the end: arrow, circle, cross | arrow, circle, cross | `<-->`, `o--o`, `x--x` | `<-.->`, `o-.-o`, `x-.-x` |

### What holds

- `diagrove mermaid --structure` accepts every exported source, and reads from it:
  the nodes in the order of their lines with the IDs, texts (as labels, a line break
  as `\n`) and shapes above; the edges in document order with their ends, line, marks,
  `length` 1 and label; the groups as `subgraphs` in the order of their lines, each
  with its text as title, its own nodes and the groups directly inside it.
- Upstream Mermaid 13.0.0 parses every exported source to the same structure (the
  oracle of M1).
- For a flowchart source S whose node shapes are among the ten above, whose links
  are normal or dotted and whose subgraphs each hold a node or a subgraph: exporting the page `diagrove mermaid S -o` writes gives a
  source with as many nodes, edges and subgraphs as S, the same labels and titles in
  the same containment, and edges joining the same labels with the same line and
  marks (an edge written the other way round counts as the same edge). The same holds
  after a live block of S is detached. Nothing is promised for the other diagram
  types, whose shapes export as plain nodes, groups and edges.

### Settled before integration (2026-12-27)

Readings asked for by the judge; they bind the builders too.

- A live block is always a node, whatever is under it. Shapes anywhere below a label
  shape or below a live block are not exported: they take no ID and no line, and an
  edge attached to one is left out.
- A live block's shape follows its style like any node's.
- `&nbsp;` gives U+0020, which is then trimmed and collapsed like any space. Only the
  references listed are decoded; any other (`&copy;`) stays as written, its `&` as
  `#38;`.
- The control characters are U+0000 to U+001F except the line feed (a tab is a
  space), and U+007F.
- With `-o`, standard output is empty.
- A file that is not a diagram file (not XML, cut off) is a file that cannot be read;
  `--page 0` is a page that does not exist.
- The round trip compares the labels and titles of S after "Text" is applied to them
  (an empty one is the element's own new ID). After a detach the former block is one
  more group, titled with its own new ID, around the whole top level; the rest is as
  the bullet says.
- "What holds" does not cover, and the judge does not hold: a text with an icon form
  (`fa:fa-name` and the like, which the flowchart parser refuses, MM5); groups nested
  deeper than 100; in the round trip, the label of an edge between a subgraph and a
  node inside it (the flowchart layout drops it; open). The bytes written follow the
  rules all the same.
- A quoted text that ends in `=` (`n1["a="]`) is read as upstream reads it, as the
  text `a=`; the flowchart parser is corrected for it in this round.
- Marks of two different kinds (settled 2026-12-27, replacing the first form of the
  link table, which wrote both, `o--x`): the start mark is not written. The flowchart
  parser itself still reads `o--x` with both marks where upstream reads the end mark
  alone and a longer link; that is a first-round difference, open.
- The round trip leaves out a source whose edge style sets `stroke-dasharray` (first
  round: it is drawn dashed, so it exports as a dotted link).
- Not stated and not judged: upper-case tags, elements never closed, a `<` that starts
  no tag, references without `;` or to invalid code points, HTML comments, a literal
  U+00A0 and other Unicode spaces, U+0080 to U+009F, a style key given twice or in
  another case, and an element under a layer that is neither a shape nor an edge.

### Editor

- The File menu has "Export structure as Mermaid". It downloads `<document name>.mmd`
  holding exactly what `to-mermaid` gives for the page shown. It is enabled whenever a
  document is open, takes no selection into account and changes nothing in the
  document.
- A live block's own source is already saved by "Save source" in the source panel
  (second round).

## Live blocks

- A live block stores source text. Its shapes are derived, never stored in the
  document, and cannot be selected on the canvas.
- Editing: double-click opens a source editor beside the canvas; the block re-renders on
  each valid parse. On a parse error the last good render stays, with the error shown.
- Source text is collaborative (it is the block's label).
- The block as a whole can be moved, scaled and connected to with edges. Themes are
  open (MM3).
- **Detach**: replaces the block's diagram with its generated shapes as ordinary
  editable elements. One-way; undo restores the block.

The contract is "Contract (M5, second round): live blocks" above.

## Fidelity target

Not pixel parity with mermaid.js. Target: the same nodes, edges, labels, grouping and
reading order, with a layout of comparable quality. Tested by structural comparison and
visual review, not image diff.

## Export

- Live block to `.mmd`: the source text, exactly.
- Native shapes to Mermaid (A9): nodes, edges, labels and containment only; positions and
  styling are dropped. Offered as "export structure". The contract is "Contract (M5, fourth
  round): export of native shapes" above.

## Open questions

- MM1 (closed for M5): hand-written parsers against upstream behaviour.
- MM2 (closed for M5): our own layered layout with compound graphs, in `layout`.
- MM3 (first answer): directives, front matter and themes are ignored; `classDef`,
  `class`, `style` and `linkStyle` are honoured. Themes are open.
- MM4 (first answer): the reference is upstream 13.0.0, used by the evals only. How a
  move to a later version is checked is open.
- MM5: Markdown strings, the `@{ shape }` form and icons.
- MM7: a live block, or any element that carries a `mermaid` property, placed under a
  live block is dropped when the outer block's file form is read (the reading rule
  cannot tell it from a generated element). Not judged; to be fixed by marking
  generated elements apart.
- MM6: a theme for a live block, and scaling of stroke widths and spacing with the
  block (only geometry and font sizes scale now).
