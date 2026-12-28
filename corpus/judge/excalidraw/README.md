# Excalidraw import: the judge's corpus

Inputs of `crates/excalidrawjudge`. Everything here is self-authored: written by hand
for the judge or made by its own code and scripts. Nothing is copied from
Excalidraw's repository, from the web or from anyone's own drawings.

- `hand/<area>.json`: hand-written cases. Each has a scene and, written out by hand
  from `docs/specs/07-excalidraw.md`, the cells and notes the import must give (or
  `"unreadable": true`). `cites` names the sentence of the contract.
- `reference/<name>.excalidraw`, `.excalidraw.svg`, `.excalidraw.png`: five of the
  judge's own scenes (`scripts/reference/excalidraw/scenes`) as the published
  `@excalidraw/excalidraw` package (0.18.1) writes them: its JSON form, and its SVG
  and PNG exports with the scene embedded. `scripts/reference/excalidraw/export.mjs`
  makes them.

The generated scenes and the broken inputs of the robustness area are made at run
time and are not stored.
