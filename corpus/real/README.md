# Real corpus tier

Full-size diagrams of the kinds people actually draw, saved the way the draw.io editor
saves them: `html=1` labels with inline formatting, `edgeStyle=orthogonalEdgeStyle`
edges, `whiteSpace=wrap`, containers, edge labels as child cells, fixed connection
points and waypoints. This tier gives the headline parity number
(docs/specs/11-testing-and-parity.md).

Every file was written from scratch for this project with invented content. None is
copied or adapted from a draw.io template, example or anyone else's diagram, and none
embeds stencil or image data; styles name only shapes that draw.io defines in code
(docs/specs/01-licensing.md, R3 and R4). The files are static: edit them by hand or in
draw.io, then regenerate the reference.

Each reference was rendered with `scripts/reference/render.sh` and checked by eye when
it was added. `X.ref.png` is the first page; `X.pN.ref.png` is page N.

| File | Pages | Cells | Covers |
|---|---|---|---|
| `architecture-web-service` | 1 | 50 | Service architecture in basic shapes: dashed zone containers, cloud, cylinders, hexagon, folder, callout, actors, rounded orthogonal edges with labels and waypoints, an `object` wrapper with a `%name%` placeholder, a shadow, an HTML ordered list, a second layer of annotations and a hidden third layer that must not render |
| `data-pipeline-multipage` | 3 | 71 | Three pages of different sizes; the second is stored compressed. Step chevrons, datastore, display, internal storage, document and delay shapes, free-standing dashed lines, a flowchart with loops, a small legend in a swimlane |
| `er-diagram-bookshop` | 1 | 88 | Six `shape=table` entities with `tableRow` and `partialRectangle` cells, `entityRelationEdgeStyle` edges with crow's-foot arrowheads, mixed bold, underline, italic and coloured text in cells |
| `flowchart-incident-triage` | 1 | 39 | Flowchart with rounded orthogonal edges, edge labels on the edge and as child cells, HTML labels (bold, italic, underline, font colour and size, a heading block), process, document, hexagon, cylinder and note shapes |
| `flowchart-order-fulfilment` | 1 | 35 | Plain top-to-bottom flowchart: terminators, decisions, process, document, parallelogram, delay and cylinder shapes, orthogonal edges with fixed exit and entry points, dashed edges with open arrows |
| `kanban-board-compressed` | 1 | 36 | A whole file stored compressed. Rounded swimlane columns, cards with shadows and two-size HTML text, small badge ellipses, an HTML list with strike-through, curved dashed edges |
| `mind-map-product-launch` | 1 | 41 | Mind map: curved `entityRelationEdgeStyle` branches in several colours and widths, pill-shaped nodes, underlined leaves drawn as `partialRectangle` |
| `network-office-lan` | 1 | 44 | Network diagram in basic shapes: clouds, cubes, cylinder, ellipses, dashed VLAN containers with mixed-weight HTML titles, thick straight links, a custom dash pattern, a vertical label, a long routed dashed edge |
| `org-chart-company` | 1 | 34 | Org chart: orthogonal tree edges through shared waypoints, `elbowEdgeStyle` edges, two-line HTML cards with a smaller grey second line, gradient fills, dashed boxes |
| `state-machine-document-review` | 1 | 32 | State machine: start and end states, a composite state as a rounded swimlane with children, a choice diamond, straight transitions with labels, curved edges, a self-loop, a multi-line state with entry and do actions |
| `swimlane-purchase-approval` | 1 | 34 | A pool of four horizontal lanes (`swimlane;horizontal=0`), tasks and decisions inside lanes, orthogonal edges between lanes whose parent is the pool |
| `timeline-platform-roadmap` | 1 | 39 | Roadmap: quarter headers, lane rows, rounded bars with a gradient, dependency edges with thin block arrows, an axis arrow, milestone diamonds with labels below the shape, a rotated triangle marker, grouped legend |
| `uml-class-library` | 1 | 51 | UML class diagram: stack-layout class swimlanes with field rows and separator lines, an HTML interface box (`overflow=fill`, paragraphs and a rule), an enumeration, generalisation, realisation, aggregation, association and dependency edges with multiplicity labels |
| `uml-sequence-checkout` | 1 | 30 | UML sequence diagram: lifelines including an actor, activation bars as children, call, return and asynchronous messages attached at fixed offsets, an `alt` frame with guards and a divider, a note |
| `wireframe-web-app` | 2 | 60 | Two wireframe pages: browser frame, form fields with grey placeholder text, a `group` of form controls, button, links as coloured underlined text, image placeholder with crossed lines, HTML entities, sidebar navigation, stat cards, a bar chart of rectangles, an HTML table label, a bulleted note |

Cell counts exclude the root and layer cells.

## Measuring

```bash
cargo run --release -p diagrove-cli -- parity corpus/real --out parity-out/real
```

To regenerate the references after editing a file (needs Docker):

```bash
scripts/reference/render.sh --force corpus/real
```

Look at each regenerated reference before committing it: draw.io renders a file with a
mistake in it without complaint.
