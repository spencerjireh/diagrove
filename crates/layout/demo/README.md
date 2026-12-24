# Layout examples

Three diagrams with their shapes scattered, and what `diagrove layout` makes of them.
`crates/cli/tests/layout.rs` checks that the command still produces the arranged files.

| Input | Command | Result |
|---|---|---|
| `flow.drawio` (`flow.png`) | `diagrove layout flow.drawio -o flow-layered-down.drawio --algorithm layered` | `flow-layered-down.png` |
| `flow.drawio` | `... --algorithm layered --direction right` | `flow-layered-right.png` |
| `org.drawio` (`org.png`) | `diagrove layout org.drawio -o org-tree-down.drawio --algorithm tree` | `org-tree-down.png` |
| `mixed.drawio` (`mixed.png`) | `diagrove layout mixed.drawio -o mixed-grid.drawio --algorithm grid` | `mixed-grid.png` |

The pictures are `diagrove render <file> -o <file>.png --background '#ffffff'`.
