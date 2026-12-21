# 07 Excalidraw

Status: draft

Covers D11, A8.

## Import

Input: `.excalidraw` JSON, and `.excalidraw.svg` / `.excalidraw.png` with an embedded scene.

| Excalidraw element | Native result |
|---|---|
| rectangle, ellipse, diamond | Shape with sketch style |
| line, arrow | Edge; bindings become connections; multi-point paths become waypoints |
| freedraw | Freehand path shape |
| text | Label, or a text shape when standalone; bound text becomes the container's label |
| image | Image shape; file data embedded |
| frame | Container |
| group | Group |
| embeddable, iframe | Placeholder with link |

Style mapping: stroke and background colour, fill style (hachure, cross-hatch, solid),
stroke width and style, roughness, roundness, opacity, font family and size, arrowheads.
The hand-drawn fonts need open-licensed equivalents shipped with the app.

The roughness seed of each element is kept so shapes do not change appearance between
renders or clients.

## Export (best effort)

Native sketch-style shapes map back to Excalidraw elements. Content with no equivalent
(stencils, HTML labels, live blocks) is exported as images. Export is not lossless and
the UI says so.

## Not supported

Excalidraw libraries (`.excalidrawlib`) on first release; live collaboration with
Excalidraw clients; its end-to-end encrypted share links.

## Open questions

- EX1: Whether the sketch renderer should match Excalidraw's rough output or draw.io's
  sketch output, since one renderer serves both. draw.io parity takes priority (D6).
- EX2: Font licensing for the hand-drawn families.
