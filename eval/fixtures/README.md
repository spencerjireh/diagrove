# Fixtures for later-stage evals

Inputs only. No harness reads these yet; they exist so the evals in
[docs/specs/12-evals.md](../../docs/specs/12-evals.md) have agreed material to start
from. Everything here was written for this project and is under the repository's
licence. Nothing is copied from the Mermaid, draw.io or Excalidraw repositories or
their documentation.

| Path | For | Contents |
|---|---|---|
| `mermaid/*.mmd` | M1, M2 | One diagram per file, covering the port order of assumption A1 (flowchart, sequence, class, state, ER) |
| `mermaid/expected.tsv` | M1 | The structure each file must parse to: counts of nodes or participants, edges or messages, and groups |
| `agent-tasks.tsv` | A1 | Tasks for an agent with their starting diagram and acceptance criteria |
| `roundtrip/*.drawio` | E1, E2 | Files whose listed features must survive open and save |
| `roundtrip/must-survive.tsv` | E1 | Per file: what to look for in the saved file |

## Mermaid samples

`expected.tsv` columns: `file`, `type`, `nodes`, `edges`, `groups`, `notes`. For a
sequence diagram `nodes` are participants and `edges` are messages; for a class diagram
`edges` are relations; for a state diagram `nodes` include the start and end
pseudo-states once each per scope they appear in; for an ER diagram `nodes` are
entities. `groups` are subgraphs, boxes, loops and alternatives, namespaces or composite
states. The counts were made by hand from the source and need checking against upstream
Mermaid when the M1 harness is built.

## Agent tasks

Columns: `id`, `start`, `task`, `acceptance`. `start` names a diagram: `empty`, or a
file in `roundtrip/` or `corpus/real/`. The acceptance criteria are written to be
checked by a program against the resulting document, not by eye. Cell names in quotes
are label texts.

## Round-trip samples

Written by hand in the form the draw.io editor saves. They are not part of the parity
corpus and have no reference renders.
