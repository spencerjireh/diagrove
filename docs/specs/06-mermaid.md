# 06 Mermaid

Status: contract for M5, first round (2026-12-24)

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

## Live blocks

- A live block stores source text and options. Its shapes are derived and read-only on
  the canvas.
- Editing: double-click opens a source editor beside the canvas; the block re-renders on
  each valid parse. On a parse error the last good render stays, with the error shown.
- Source text is collaborative (CRDT text).
- The block as a whole can be moved, scaled, connected to with edges, and styled with a
  theme.
- **Detach**: replaces the block with its generated shapes as ordinary editable elements.
  One-way; undo restores the block.

## Fidelity target

Not pixel parity with mermaid.js. Target: the same nodes, edges, labels, grouping and
reading order, with a layout of comparable quality. Tested by structural comparison and
visual review, not image diff.

## Export

- Live block to `.mmd`: the source text, exactly.
- Native shapes to Mermaid (A9): nodes, edges, labels and containment only; positions and
  styling are dropped. Offered as "export structure".

## Open questions

- MM1 (closed for M5): hand-written parsers against upstream behaviour.
- MM2 (closed for M5): our own layered layout with compound graphs, in `layout`.
- MM3 (first answer): directives, front matter and themes are ignored; `classDef`,
  `class`, `style` and `linkStyle` are honoured. Themes are open.
- MM4 (first answer): the reference is upstream 13.0.0, used by the evals only. How a
  move to a later version is checked is open.
- MM5: Markdown strings, the `@{ shape }` form and icons.
