# Excalidraw import and export: the judge's corpus

Inputs of `crates/excalidrawjudge`. Everything here is self-authored: written by hand
for the judge or made by its own code and scripts. Nothing is copied from
Excalidraw's repository, from the web or from anyone's own drawings.

- `hand/<area>.json`: hand-written cases. Each has a scene and, written out by hand
  from `docs/specs/07-excalidraw.md`, the cells and notes the import must give (or
  `"unreadable": true`). `cites` names the sentence of the contract.
- `export/<area>.json`: hand-written cases of the export. Each has the cells of a
  page (`cells`, inside one layer `1`) and, written out by hand from the export
  contract, the elements, `files` and notes `to-excalidraw` must give. An element
  names a template of `export/templates.json` with `like` and gives what differs;
  `{"$bag": [...]}` is an array in any order, `{"$null_or_absent": true}` a member
  that may be missing. A drawn shape (fourth round) has `cell`, the cell's box that
  the element's box must contain, in place of `x`, `y`, `width` and `height`, and no
  entry in `files`: its picture is held by the judge's checks. A note written
  `{"maybe": "<line>"}` may be missing. `cites` names the sentence of the contract.
- `reference/<name>.excalidraw`, `.excalidraw.svg`, `.excalidraw.png`: five of the
  judge's own scenes (`scripts/reference/excalidraw/scenes`) as the published
  `@excalidraw/excalidraw` package (0.18.1) writes them: its JSON form, and its SVG
  and PNG exports with the scene embedded. `scripts/reference/excalidraw/export.mjs`
  makes them.

The generated scenes and the broken inputs of the robustness area are made at run
time and are not stored.
