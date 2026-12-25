# 02 Architecture

Status: draft

## Shape of the system

One Rust workspace. The same core crates compile to `wasm32-unknown-unknown` for the
browser client and natively for the server, so parsing, conversion, layout and the
document model exist once.

```
browser (WASM)                              server (native)
+-------------------------------+           +------------------------------+
| app-web: UI, input, canvas    |           | server: HTTP, WebSocket, auth |
|   render  text  ui            |  <-----> |   sync  store  api  mcp       |
|   model  sync  compat-*  mermaid          |   model  compat-*  mermaid    |
+-------------------------------+           +------------------------------+
```

## Crates

| Crate | Purpose | Targets |
|---|---|---|
| `model` | Plain document model: the read API every other crate uses, tree queries, order keys | wasm, native |
| `replica` | Editable document: CRDT storage (Loro), operations, change events, per-user undo, snapshots and updates | wasm, native |
| `geom` | Points, rects, paths, transforms, hit testing | wasm, native |
| `style` | Typed styles; draw.io style-string parse and print | wasm, native |
| `shapes` | Built-in shape geometry; stencil XML interpreter | wasm, native |
| `routing` | Edge routing (ported from draw.io) | wasm, native |
| `text` | Rich text model, HTML subset parser, layout | wasm, native |
| `scene` | Turns a document page into a display list | wasm, native |
| `render` | Draws a display list: wgpu backend, plus SVG and PNG export | wasm, native |
| `compat-drawio` | `.drawio` import and export; clipboard XML | wasm, native |
| `export` | SVG and PNG export of a document with draw.io's export options (scale, border, background, shadow, grid, selection, all pages) and editable images that carry a copy of the diagram; see 05-rendering-and-text, "Image export" | wasm, native |
| `library` | Catalogue of built-in shapes for the shape panel: entries, search, entry to new element. Data only | wasm, native |
| `compat-excalidraw` | Excalidraw import and export | wasm, native |
| `mermaid` | Mermaid parsers, layout, output as model fragments; expansion of live blocks, used by `scene` and `compat-drawio` | wasm, native |
| `graphlayout` | Layered layout of graphs with nested clusters, on boxes alone (no document types), used by `mermaid` | wasm, native |
| `sync` | Sync protocol, shared by client and server | wasm, native |
| `app` | Editor shell: panels, canvas, selection, hit-testing, the `Editor` command seam, WASM entry point and browser glue (the `ui` and `app-web` of the first plan, as one crate for now) | wasm; native for tests |
| `store` | Persistence in Postgres through `sqlx`: users, identities, sessions, documents and versions, grants, links, tokens, audit; migrations (D25, 08 "Storage") | native |
| `server` | HTTP server (`axum`): sign-in (OIDC and GitHub OAuth), sessions, the HTTP API contract of 08, static editor and viewer, share links; later the sync WebSocket | native |
| `api` | HTTP API and MCP server over the model | native |
| `cli` | `render`, `export`, `convert`, `apply` (operations from JSON), `parity` and the eval commands | native |
| `parity` | Corpus runner and image diff | native |

Dependency rule: `model`, `geom`, `style` depend on nothing above them. `scene` is the
only crate that knows both the model and the renderer's display list. `render` never
sees the model.

`export` sits above `scene`, `render` and `compat-drawio`: it builds a page's display
list, frames and paints it (`render::paint_into`, `render::svg_items`), and writes the
diagram copy with `compat-drawio`'s exporter and `compat_drawio::embed`. It reads no
files and has no native-only dependency, so the editor can call it in the browser
(checked with `cargo check --target wasm32-unknown-unknown -p diagrove-export`).

## Render pipeline

```
document page -> scene (resolve styles, shapes, routing, text layout) -> display list -> render backend
```

The display list is plain data: filled and stroked paths, glyph runs, images, clips,
transforms. Backends:

- `wgpu` for the interactive canvas (WebGPU, WebGL2 fallback).
- SVG and PNG for export, the CLI and the parity runner. The CPU PNG path must produce
  the same output on every machine, since parity results depend on it.

## Libraries in use

| Purpose | Crate | Notes |
|---|---|---|
| XML parsing | `roxmltree` | DTDs rejected by default |
| Inflate | `flate2` | Pure-Rust backend |
| CPU rasteriser | `tiny-skia` | Deterministic; builds for WASM |
| Shaping | `harfrust` | Shapes in font units; positions are scaled afterwards |
| Font metrics, glyph outlines | `skrifa` (with `read-fonts`) | Unhinted outlines in font units; shares one parsed font with `harfrust` |
| PNG decode, diff | `image` | PNG feature only |
| CLI | `clap` | |
| JSON form of operations | `serde`, `serde_json`, `schemars` | Behind the `serde` and `schema` features of `geom`, `model` and `replica`; only `cli` turns them on, so the browser builds do not carry them |
| UI toolkit | `egui`, `eframe` 0.38 | Default features off; feature `wgpu`. egui's default fonts are left out (their licences are outside `deny.toml`); the UI uses the bundled Liberation faces |
| GPU | `wgpu` 30 | Features `webgpu`, `webgl`, `wgsl`: WebGPU with a WebGL2 fallback |
| HTTP server | `axum` 0.8, `tokio`, `tower` 0.5, `tower-http` 0.7 (feature `fs` only) | MIT. `crates/server` only; nothing in the browser build depends on the server crates |
| Database | `sqlx` 0.9 (Postgres, tokio, rustls on ring with native roots, migrations) | MIT OR Apache-2.0. Queries are built at run time and exercised by the integration tests; not compile-time checked |
| Outgoing HTTP (identity providers) | `reqwest` 0.12 with `rustls-tls-native-roots` | MIT OR Apache-2.0. 0.13 was not used: its platform verifier pulls `webpki-root-certs` (CDLA-Permissive-2.0, outside `deny.toml`). rustls uses the `ring` provider; `aws-lc-rs` is avoided because `aws-lc-sys` carries the OpenSSL licence |
| OAuth, OIDC, JWT checks, signing | `ring`, `sha2`, `base64` | Apache-2.0 AND ISC (ring). Written for Diagrove instead of `openidconnect`, `oauth2` and `jsonwebtoken`: `jsonwebtoken`'s RSA path needs `rsa` (RUSTSEC-2023-0071) or `aws-lc-rs`. Accepts RS256/384/512, PS256/384/512, ES256/384 and EdDSA; never `none` or HMAC |
| Times | `time` 0.3 | MIT OR Apache-2.0. `chrono` is not used: RUSTSEC-2026-0543 marks it unmaintained |
| Export zip | `zip` 9 (no default features: stored entries only) | MIT |
| Addresses | `ipnet`, `url` | MIT OR Apache-2.0 |
| Logging | `tracing`, `tracing-subscriber` | MIT |

Text is emitted as glyph outlines, so the PNG and SVG backends share one text path and
need no font support of their own. `cosmic-text` was considered and not used: the
renderer needs direct control of line boxes to match browser layout.

The `style` crate currently keeps the style string as ordered raw segments with typed
getters; the typed property set described in 03-document-model is built on top of it
when editing arrives (M2).

## UI toolkit (AR1, decided 2026-12-16)

`egui` with `eframe`, drawing through `wgpu`. Fixed beforehand: UI and canvas are drawn
by Rust/WASM through wgpu (WebGPU, WebGL2 fallback), not by DOM widgets (D9).

Versions and facts as checked on 2026-12-16; sizes are of a minimal spike of each of the
first two (menu or buttons, text field, list, a textured canvas), built `opt-level=s`
with LTO, run in Chromium on WebGPU and with WebGL2 forced.

| | egui / eframe 0.38.1 | iced 0.14.0 | Xilem / Masonry 0.5 + Vello | Slint 1.19 | Custom layer |
|---|---|---|---|---|---|
| Licence | MIT OR Apache-2.0 | MIT | Apache-2.0 | GPL-3.0-only or royalty-free or commercial: fails the permissive-only rule | ours |
| Web, WebGPU | ran | ran | `masonry_winit` did not compile for wasm32 (upstream issue 1848) | supported, documented as not recommended for web | to write |
| Web, WebGL2 | ran | ran; colours differed from the WebGPU path | Vello needs compute shaders, so none | yes | to write |
| IME | hidden DOM input element kept at the caret | no DOM input in the spike; CJK IME on WASM is an open issue (2843) | not reached | partial | to write |
| Clipboard | browser copy/cut/paste events | open issue on wasm (2108) | not reached | partial | to write |
| Accessibility | AccessKit tree on native only; nothing on web | none | AccessKit on native | none on web | to write |
| Widgets needed (menus, tabs, lists, text fields, colour picker) | all present | no menu bar or colour picker built in | few | all | none |
| Spike size, raw / gzip | 6.7 MB / 2,282,298 B | 5.4 MB / 1,662,508 B | not built | not built | not built |
| Releases in the last 12 months | about 11 | 1 | several, pre-1.0 | many | - |

Why egui: it is the only candidate that ran on both WebGPU and WebGL2 with working text
input, clipboard and the widgets the layout in 10-ui needs. iced is smaller but lacks
the IME path, a menu bar and a colour picker, and its text did not show in the spike
without extra font setup. Xilem does not build for the web today. Slint's licence rules
it out. A custom layer would mean writing text input, IME and every widget ourselves
for no measured gain. Costs accepted: immediate mode redraws the whole UI on each
repaint (it repaints only on input, not continuously), and its look takes work to make
our own.

Not covered by the spike: Firefox and Safari (see 10-ui, "Verified").

## Canvas drawing (decided 2026-12-16)

The canvas shows the output of the CPU rasteriser (`render`, tiny-skia), cut into
512 px tiles that are uploaded as textures and composited by the GPU. There is no
second, GPU vector rasteriser.

- Tiles are rasterised in the pixel grid of the image `diagrove render` would produce at
  scale = zoom x device pixel ratio (`render::rasterize_region`), and drawn snapped to
  device pixels. So at any zoom the canvas is the CPU render, crisp, and at 100% it
  equals the PNG export (05-rendering-and-text, RT5).
- While the view moves, the frame shows what it has: tiles of the current scale where
  they exist, otherwise the last complete scale or a low-resolution overview of the
  whole page (longest side at most 2,048 px, kept for as long as the page is open),
  stretched. Tiles whose cost is above the frame budget (6 ms) wait until the view has
  been still for 120 ms. So a zoom in progress is soft and sharpens after it stops.
- tiny-skia's output depends on where the pixmap edge cuts an item (hairlines and
  curves). Items cut by a tile edge are drawn through a scratch buffer that covers the
  whole item (limit 8,000,000 px), so a tile equals the same region of a whole render.
  At scale 1 this is exact for every page of `corpus/real` and `corpus/feature` (test
  `tiles_reassemble_into_the_reference_render`); at fractional scales a few pixels
  differ by up to 4 levels of 255, from the rounding of the translation in f32.
- Cache: 160 tiles, least recently drawn dropped first.

A GPU vector path was assessed and not built: Vello needs WebGPU compute shaders and has
no WebGL2 path; a tessellating path (lyon, in maintenance mode) or `vello_gpu` would be a
second rasteriser whose antialiasing cannot equal tiny-skia's pixel for pixel, which
breaks the rule that the canvas matches the export. This is a judgement from their
documentation, not a measurement.

Measured on 2026-12-16: headless Chromium 148 with the real GPU (Apple M6, Metal),
1800 x 1300 CSS px, synthetic diagrams from `robust::synth`, 360 frames per run. The
display rate is 60 Hz, so 60 fps is the ceiling. WebGPU and WebGL2 gave the same
figures within noise; the worse of the two is shown.

| Cells | Pan, fps (p99 frame) | Continuous zoom, fps (p99 frame) | Discrete zoom step: time until sharp | Worst frame while sharpening | Open, until sharp |
|---|---|---|---|---|---|
| 100 | 60 (18.5 ms) | 60 (18.4 ms) | 200 to 250 ms | 18.6 ms | 0.25 s |
| 1,000 | 60 (18.6 ms) | 60 (18.4 ms) | 200 to 320 ms | 39 ms | 0.5 s |
| 5,000 | 60 (18.4 ms) | 60 (18.5 ms) | 200 to 480 ms | 125 ms | 1.1 s |

All of this is at device pixel ratio 1. Runs with an emulated ratio of 2 are not
counted: the headless browser reported a 1x backing store for the canvas under
emulation, so they did not draw at 2x (and the UI came out double size there, which
needs checking on a real high-density display). A 2x display has four times the pixels
to rasterise; expect sharpening to take longer. The time until sharp includes the
120 ms wait.

Limits of this design, all measured above or following from it:

- During a continuous zoom on a diagram whose tiles cost more than the budget (1,000
  cells and up here), no new tiles are drawn, so the picture is a stretched stand-in
  until the zoom stops. Before this rule the same run gave 35 fps at 1,000 cells and
  13 fps at 5,000.
- Rasterising runs on the main thread, one tile at a time, and a tile is never split.
  After the view stops, single frames of up to 39 ms (1,000 cells) and 125 ms (5,000
  cells) occur while tiles are drawn. A worker would remove these; not done.
- Panning into an area with no tiles shows the overview until the view rests.

### Editing (2026-12-17)

- An edit updates the display list in place: the changed elements, everything below
  them and their attached edges are rebuilt by the scene builder from a cut-down copy
  of the page (those elements, their ancestors and their edges' terminals) and their
  items replace the old ones. Adding, removing, reordering or reparenting elements
  rebuilds the page. Test: in-place updates equal full builds on every real and feature
  page. The drawing's bounds after an in-place update are estimated from what is
  painted (up to 38 units off the builder's export bounds in that test); they only
  steer fitting and the page sheets.
- Tiles are numbered from a corner fixed when the page is first shown, so an edit that
  grows the drawing does not move the grid; tiles under an edit are marked stale and
  stay on screen until redrawn.
- A drag is previewed without touching the document: the affected elements are built
  with the draft geometry and rasterised into one overlay texture in the tiles' pixel
  grid, and the tiles leave them out. Expensive tiles wait until release.

Drag frame rate, measured 2026-12-17 the same way as the table above (headless Chromium
148, Apple M6, 1800 x 1300 CSS px, `robust::synth` diagrams, 360 frames, a shape near
the canvas centre dragged in a circle, a new position every frame; `bench drag`):

| Cells | View | WebGPU fps (p99 frame) | WebGL2 fps (p99 frame) | Worst frame |
|---|---|---|---|---|
| 100 | fit (100%) | 60 (17.3 ms) | 60 (18.5 ms) | 18.7 ms |
| 1,000 | fit (50%) | 59.9 (20.4 ms) | 59.9 (19.5 ms) | 21.8 ms |
| 1,000 | 100% | 60 (17.3 ms) | 60 (18.5 ms) | 21.4 ms |
| 5,000 | fit (23%) | 57.4 (45.1 ms) | 57.6 (45.5 ms) | 48.9 ms |
| 5,000 | 100% | 59 (28.5 ms) | 58.9 (28.4 ms) | 43.8 ms |

Pan and zoom were 60 fps at all three sizes; a drag keeps 60 fps at 100 and 1,000
cells and drops to 57 to 59 fps at 5,000, with up to 10 frames of 360 over 20 ms. The
slow frames are the tiles that hide the dragged shape being redrawn at the start of
the drag (worst tile 47 ms); the preview itself costs under 0.5 ms a frame. Not
measured: dragging a large selection, a 2x display.

## Bundle size (AR3, measured 2026-12-16)

| Build | wasm raw | wasm gzip -9 | JS raw / gzip |
|---|---|---|---|
| Stopgap viewer (`crates/web`) | 7,213,132 B | 3,276,736 B | - |
| Editor shell (`crates/app`) | 15,499,438 B | 5,432,801 B | 161,094 / 24,050 B |
| Editor with editing and the replica (2026-12-17) | 20,822,029 B | 6,823,293 B | 167,030 / 25,030 B |

Linking the replica (Loro) and the editing code added 5,322,591 B raw and 1,390,492 B
gzipped to the module (+34% and +26%); 03-document-model estimated about 1.1 MB gzip for
Loro alone.

The editor build has no size budget yet and nothing is loaded lazily: the Liberation
fonts, the renderer, egui and wgpu with both backends are in the one module. Start-up
in headless Chromium from a local server with a warm cache: about 180 ms (WebGPU) and
120 ms (WebGL2) from module load to the app running. A cold start over a network was
not measured.

## Milestone 1 subset

The viewer milestone needs only: `geom`, `style`, `shapes`, `routing`, `text`, `scene`,
`render` (CPU and SVG backends first), `compat-drawio` (import), `cli`, `parity`, and a
minimal `model`. The wgpu backend, `ui`, `sync` and the server come after.

## Open questions

- AR1: decided 2026-12-16: egui/eframe on wgpu (see "UI toolkit").
- AR2: CPU rasteriser is `tiny-skia` (decided 2026-12-14). Open: whether the GPU path
  shares its tessellation.
- AR3: WASM bundle size budget and whether stencil packs and fonts load lazily. Measured
  for the editor shell (see "Bundle size"); budget and lazy loading still open.
  The CRDT library (Loro, DM1) adds about 1.1 MB gzip before `wasm-opt`, measured in
  `spikes/crdt`.
- AR4: decided 2026-12-16 for IME and clipboard: eframe keeps a hidden DOM input element
  at the text caret, which receives composition events, and uses the browser's
  copy/cut/paste events. This does not conflict with D9, which is about rendering. Seen
  working for plain typing in a text field; IME composition itself was not exercised
  (label editing is M2-8). The accessibility tree is RT4 (05-rendering-and-text).
