# 06 Mermaid

Status: draft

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

- MM1: Port the upstream grammars or write parsers by hand against the upstream test suites.
- MM2: Write the layered layout ourselves or use an existing Rust crate; licence and
  quality check needed.
- MM3: How much of Mermaid's theming and config (`%%{init}%%`) to honour.
- MM4: How to track upstream syntax changes; pin a Mermaid version per release.
