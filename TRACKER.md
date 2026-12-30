# Diagrove project tracker

Last updated: 2026-12-21

How to use this file: it is the single place for status. Update task states and the
parity table in the same change as the work. Decisions and assumptions are defined in
[docs/specs/00-overview.md](docs/specs/00-overview.md); record changes to them in the
change log at the bottom.

Task states: `[ ]` not started, `[~]` in progress, `[x]` done, `[!]` blocked.

The project was developed privately under the working name Tessera until the public
release on 2026-12-21, when it was renamed Diagrove. Pull-request numbers (`#n`) in
entries before that date refer to the private development repository.

## Current focus

**M3 second half: co-editing, with accounts live.** Accounts are live since 2026-12-21
on https://diagrove.spencerjireh.com (open signup with GitHub and Google; a
development instance runs invite only). The contract judge passes every case against
the server (EV-30), and the security review's high and medium findings are fixed
(DP-12). Co-editing is built to the contract in 08 and passes both judges (EV-19,
EV-31) and a two-person browser run against the real server; production has it since
v0.4.0 (2026-12-24). M3 is complete except backup and restore (M3-14), which the owner
deferred on 2026-12-24 until the core product is done (R11: no backups meanwhile).

**M4 Agent API.** The contract is in 09 ("Agent API contract"): live reads of a page
as outline, elements or image, an atomic batch of operations, auto-layout, agent
presence and an MCP endpoint. The server, the layout crate and the independent judge
are built and merged, and the judge passes 119 of 119 cases against the server
(2026-12-24). Not released to production. Left in M4: evaluating the outline with real
agents (M4-8, EV-20), which the owner deferred on 2026-12-24 until Diagrove is used
through AI MCP clients.

**M5 Mermaid, first round.** The contract is in 06 ("Contract (M5, first round)"):
flowcharts and sequence diagrams from source to native shapes, by `diagrove mermaid`
and the crate `mermaid`. Both diagram types, the compound layered layout and the
independent judge are built and merged; the judge passes 3312 of 3312 cases
(2026-12-24), 290 of them structures compared with upstream Mermaid 13.0.0. Not
released to production. Live blocks (M5-5 to M5-7) are built and merged (2026-12-25):
a block is one shape whose label is its source, its shapes are derived when drawn and
when written to a file, `Detach` makes them real, and the editor has the source panel.
The judge passes 6647 of 6647 (M4 3335). Not released to production. Open after this
round: MM7 (elements with a `mermaid` property under a block), no copy and paste of
blocks (the editor has none yet), a block resized by keys or inside a group does not
keep its aspect.
Class, state and ER diagrams (M5-8) are built and merged (2026-12-26) to 06
"Contract (M5, third round)"; the judge passes 12244 of 12244 (5179 on the three
types; 12240 on first contact). Not released to production. Open after this round:
underline is not drawn (static members), a note in a left-to-right state diagram sits
above rather than beside its state, cardinality texts get no layout room of their own,
and how `style` and `classes` show in the file for the three types is not judged.
Structure-only Mermaid export (M5-9) is built and merged (2026-12-27) to 06 "Contract (M5, fourth round)": `diagrove to-mermaid` and the editor's "Export structure as Mermaid"; the judge passes 16614 of 16614 (4370 on the export) on first contact. A quoted flowchart text ending in `=` is now read as upstream reads it. Open after this round: the flowchart layout drops the label of an edge between a subgraph and a node inside it; the flowchart parser reads marks of two kinds (`o--x`) where upstream reads the end mark alone; texts with icon forms and groups nested deeper than 100 export but do not read back; compressed pages are not judged for the export. M5 is complete except for those open points. M6 import (M6-1, M6-2, M6-5, M6-7) is built and merged (2026-12-28): `diagrove from-excalidraw`, opening and pasting scenes in the editor, judge 8041 of 8041. Sketch drawing (M6-6, M6-8) and hand-drawn fonts (M6-3) merged 2026-12-28. Excalidraw export (M6-4, M6-10) merged 2026-12-30. Image fallback (M6-9) merged 2026-12-30; M6 is complete apart from the open points under M6-6, M6-4 and M6-9. Production runs v0.5.0 since 2026-12-30. Now: M7 Release.

**M1 viewer, after the 2026-12-24 round.** Real diagrams now pass: 13 of 18 real pages
and all 8 feature pages on the strict diff, and 390 of 546 independently written judging
pages (265 before). Still open: stencil libraries (M1-12 to M1-14), sketch style,
`.drawio.svg` and `.drawio.png` input, the smoothing of turned outlines, and the gaps
listed under "State of the partly done items". Readiness thresholds are still to be set
(EV-16).

## Milestones

| ID | Milestone | Outcome | State |
|---|---|---|---|
| M0 | Foundations | Workspace, CI, licence checks, reference environment, first corpus files | Mostly done |
| M1 | Viewer parity | Read-only `.drawio` renderer, measured against draw.io | In progress |
| M2 | Editor | Single-user editing with lossless `.drawio` export | Not started |
| M3 | Collaboration | Server, accounts, real-time co-editing, version history | In progress: accounts first |
| M4 | Agent API | HTTP API and MCP server | In progress: server built, layout and judge open |
| M5 | Mermaid | Rust Mermaid port and live blocks | Not started |
| M6 | Excalidraw | Import and best-effort export | Import built; look, fonts, export open |
| M7 | Release | Packaging, docs, legal review, public release | Not started |
| EV | Evals | Verification plan, scorecard and gates for every stage; runs alongside all milestones | In progress |

M5 depends only on the model and renderer, so it can run in parallel with M2 to M4.

## Parity

Pages passing over pages total, per corpus tier (see [11-testing-and-parity](docs/specs/11-testing-and-parity.md)).

| Date | Upstream commit | unit | feature | real | Notes |
|---|---|---|---|---|---|
| 2026-12-14 | `9d42d1c` (images pinned by digest) | 61 / 61 | 3 / 8 | none yet | First run. Unit files cover only features built so far. Feature tier fails on orthogonal and curved edges, HTML labels, swimlanes, shadows and gradients. |
| 2026-12-14 | `9d42d1c` (images pinned by digest) | 61 / 61 | 3 / 8 | 1 / 18 | Real tier added: 15 files, 18 pages. Known gaps on the 17 failing pages, by pages affected: HTML label formatting 12, orthogonal routing 11, swimlane shape 6, rounded edge corners 6, note shape 5, document shape 4, curved edges 3, edge label cells 3. The one pass (`org-chart-company`) is not a true match: bold text, font sizes and gradients are missing and fall under the diff thresholds (TP1). |
| 2026-12-15 | `9d42d1c` (images pinned by digest) | 148 / 148 | 4 / 8 | 1 / 18 | After merging the edge router, text engine swap, real corpus and viewer. The router is no longer a reported gap. The one real pass is not a faithful match (see the row above). External tier (other projects' diagrams, local only): 0 / 21 pages. Largest remaining gaps on both: HTML label formatting, then swimlane, table and note shapes, curved edges, edge labels. |
| 2026-12-16 | `9d42d1c` (images pinned by digest) | 142 / 148 | 4 / 8 | 0 / 18 | Strict diff from here on (earlier rows used the tolerant diff). After HTML labels. Judge tier 198 / 299 (labels 123 / 149, edges 56 / 89, shapes 19 / 61). External tier 41 / 364 pages from 300 files. Feature coverage 48 of 731 (54.9% weighted by use). Mean graded scores: unit 0.997, real 0.935, judge 0.952, external 0.880. |
| 2026-12-24 | `9d42d1c` (images pinned by digest) | 260 / 271 | 7 / 8 | 0 / 18 | Strict diff. After the edge work and the paint features (gradients, shadows, rounded polygons, glass, caps and joins, colour forms): 19 paint unit files added, 16 pass. Judge folders: shapes 23 / 61, edges 72 / 89, labels 127 / 149, containers 2 / 49, shapes2 1 / 80, images 0 / 21, edges2 45 / 54, paint 8 / 43. What still fails on paint is the outline of turned shapes and thick slanted strokes, a difference between rasterisers (05-rendering-and-text, "Paint"). |
| 2026-12-24 | `9d42d1c` (images pinned by digest) | 357 / 368 | 8 / 8 | 13 / 18 | Strict diff. After the viewer round (#16 to #20): shapes, perimeters, containers, images, edges, paint. Tolerant diff: 368, 8, 17. Judge tier 390 / 546 strict, 501 tolerant, on files written without sight of the renderer: containers 29 / 49, shapes 34 / 61, shapes2 37 / 80, images 8 / 21, edges 80 / 89, edges2 45 / 54, paint 25 / 43, labels 132 / 149. Before the round the same 546 pages scored 265. The 11 unit failures are outlines of turned shapes and thick slanted strokes (rasteriser smoothing, not geometry). Stencil libraries (M1-12 to M1-14) are not started. |

## M0 Foundations

Exit: CI is green on an empty workspace, the reference container renders a `.drawio`
file to PNG, and the parity runner reports 0 of N on a first corpus.

- [x] M0-1 Check draw.io licence terms and write the reuse policy (01-licensing)
- [x] M0-2 Create repository, licence, notice, specs, tracker
- [ ] M0-3 Confirm the project name is free to use; rename if not
- [x] M0-4 Cargo workspace with the M1 crates as empty shells (02-architecture)
- [x] M0-5 CI: format, lint, test, `cargo deny`, WASM build
- [x] M0-6 CI check that rejects upstream stencil, icon or template files (01-licensing R3)
- [x] M0-7 Upstream source survey: is the JS readable, where routing and shape code live (L1)
- [ ] M0-8 Inventory of third-party code bundled upstream (L2)
- [ ] M0-9 Fetch script for stencils at the pinned commit into `vendor/drawio-assets/`
- [x] M0-10 Reference environment container: upstream draw.io plus headless export, fixed fonts
- [x] M0-11 Choose the shipped font set and stand-ins for common families (RT2)
- [x] M0-12 Corpus: first 30 unit-tier files, authored by us, with reference renders
- [x] M0-13 `parity` runner: image diff, HTML report, JSON summary
- [x] M0-14 Generate the full draw.io style-key list from upstream source (DC1): `scripts/extract-upstream-features.py` writes `eval/features.tsv` (shapes, style keys, edge styles, perimeters, markers); `scripts/feature-coverage.py` counts what the renderer recognises
- [ ] M0-15 Tie the reference images to the pinned source commit (they are pinned by image digest only)
- [ ] M0-16 Run CI for the first time once the repository has a remote (the workflow is untested)

Notes on done items:
- M0-9 (stencil fetch script) is deliberately left until the stencil interpreter (M1-12).
- M0-11: Liberation Sans is embedded; Serif and Mono are in `assets/fonts` but not yet used by the renderer.
- M0-12: 61 unit files and 8 feature files, generated by `diagrove corpus-gen corpus`.

## M1 Viewer parity

Exit: 95 percent of unit and feature tiers and 85 percent of the real tier pass; every
corpus file imports without error; unknown content renders as placeholders; the viewer
runs in a browser from a static page.

Format and model
- [x] M1-1 `.drawio` container: read `mxfile`, compressed and uncompressed pages
- [x] M1-2 Read-only model: pages, layers, elements, passthrough (03-document-model)
- [~] M1-3 Style-string parser to typed properties with passthrough
- [~] M1-4 `UserObject` / `object` wrappers, custom properties, placeholders
- [ ] M1-5 Read `.drawio.svg` and `.drawio.png`

Rendering core
- [x] M1-6 `geom`: paths, transforms, bounds
- [x] M1-7 Display list and CPU PNG backend, deterministic across platforms
- [x] M1-8 SVG backend
- [~] M1-9 Fills, strokes, dashes, gradients, shadows, opacity, rounding, rotation, flips

Shapes
- [~] M1-10 General shape set (ported)
- [~] M1-11 Containers, groups, collapsed state, swimlanes, tables
- [ ] M1-12 Stencil XML interpreter
- [ ] M1-13 Stencil pack loading; placeholder when missing
- [ ] M1-14 Code-defined libraries: flowchart, arrows, UML, ER, BPMN, then the rest
- [~] M1-15 Images: PNG, JPEG, SVG, data URIs
- [ ] M1-16 Sketch style with seeded generator
- [ ] M1-36 Plain labels (no `html=1`) ignore the shape's label area and label position: a swimlane's title is drawn in its body and a label set below a shape is drawn over it (found 2026-12-30)

Edges
- [~] M1-17 Perimeters and connection points per shape
- [x] M1-18 Straight and waypoint edges, arrowhead set
- [x] M1-19 Orthogonal, elbow, entity-relation, isometric routing (ported)
- [~] M1-20 Curved and rounded edges, line jumps, loops, parallel edges
- [x] M1-21 Edge labels and their positioning

Text
- [~] M1-22 Font loading, shaping, plain text layout with wrap, alignment, overflow
- [x] M1-23 Measure HTML constructs across the corpus and fix the subset (DC2)
- [x] M1-24 HTML subset parser and inline layout
- [x] M1-25 HTML block layout, lists, tables
- [x] M1-26 Text parity scoring: text regions scored apart from shapes by ink profile, in the strict diff (12-evals)

Delivery
- [x] M1-27 CLI: `render` and `convert` to PNG and SVG
- [x] M1-28 wgpu backend with pan and zoom (as CPU tiles composited through wgpu, WebGPU with WebGL2 fallback; 02-architecture "Canvas drawing")
- [x] M1-29 WASM viewer page: open a file, navigate pages
- [~] M1-30 Corpus growth: feature and real tiers
- [~] M1-31 Fuzzing of the `.drawio`, style and HTML parsers (`fuzz/` targets and property tests in `crates/robust` cover import, style strings and the whole pipeline; the HTML label parser gets a target once M1-23 lands)
- [x] M1-32 Replace `rustybuzz` (flagged unmaintained, RUSTSEC-2026-0206) with `harfrust` + `skrifa`; remove the ignore in `deny.toml`
- [x] M1-33 Edge labels: child label cells, perpendicular offset, default background
- [x] M1-34 Tighten the diff: separate text scoring, smaller region limit (11-testing TP1). Done as EV-2

State of the partly done items:
- M1-3: style strings parse and print losslessly; the typed property set is getters only.
- M1-4: wrappers and custom properties are read; placeholders (`%name%`) are not substituted.
- M1-9: fills, strokes, dashes, opacity, rotation, flips, rounded rectangles and polygons, gradients, shadows, glass, caps and joins, CSS colour forms. No sketch style; the outlines of turned shapes and thick slanted strokes differ from the reference at the edge (05-rendering-and-text, "Paint").
- M1-10: every code-defined shape of the General, flowchart-basic and UML palettes (`diagrove_shapes::SHAPE_NAMES`), `direction`, named styles, `inherit` colours, label bounds per shape. Not done: `ext` symbols, lifeline participant icons, `glass`, square caps on dashed partial rectangles; rotated shapes still differ in edge smoothing (renderer).
- M1-11: swimlane (header, `startSize`, `horizontal`, `swimlaneLine`, `swimlaneFillColor`, child offset), table, table row, partial rectangle, group, collapsed cells. Not done: `tableRender=collapsed`, table stripes.
- M1-15: `shape=image` and `image=` on rectangles and labels with PNG, JPEG and SVG data URIs, `imageAspect`, alignment, background and border. Remote addresses are not fetched (placeholder and a note in `info`). Not done: GIF, WebP, `clipPath`.
- M1-17: every perimeter except `cloudPerimeter` and `outlinePerimeter` (they need the browser's path geometry; rectangle used, with a note); fixed and floating points.
- M1-18: every arrowhead draw.io registers (`mxMarker`, `Shapes.js`, the ER and SysML sets), with fill, size, own fill and stroke colours. An unknown arrow name draws none, as in draw.io.
- M1-19: also segment, side-to-side, top-to-bottom and loop styles, port constraints, jetty sizes and perimeter spacing. Not ported: `sourcePort`/`targetPort`, `sequenceEdgeStyle`, ties, `snapToPoint`.
- M1-20: rounded edge corners, self-loops, curved and bezier edges, line jumps (arc, gap, sharp, line) on straight edges, the edge shapes `flexArrow`, `link`, `arrow`, `arrowConnector`, `filledEdge`, `pipe`, `wire`, and edges that end on edges. Open: `trimCurve`, line jumps on curved edges (`curveGeometry=1`), `labelPlacement=auto`, `taperedArrow`, the miter limit and round joins of `flexArrow` and `link` at sharp bends. draw.io does not spread parallel edges when it paints, so there is nothing to do for them.
- M1-22: plain text with wrap and alignment in Liberation Sans. No underline, vertical text or other families.

## M2 Editor

Exit: a person can build and edit a diagram end to end and export a `.drawio` file that
passes the round-trip tests.

- [x] M2-1 Choose the CRDT library and finalise the model (DM1 to DM4): Loro; decisions and measurements in 03
- [x] M2-2 Choose the UI toolkit (AR1): egui/eframe on wgpu
- [x] M2-3 Model operations and per-user undo (`crates/replica`)
- [x] M2-4 Selection, move, resize, rotate, snapping, guides (`crates/app`; drop-target reparenting and resizing children of rotated groups not done, see 10-ui)
- [~] M2-5 Edge creation and editing: connection points, waypoints, segments (`crates/app`, `diagrove interact`; differences from draw.io in 10-ui). Independent score 2026-12-20, `diagrove interactions corpus/judge/interact`: 145 of 189 cases match draw.io (rotate 12/12, edge-create 19/20, keys 9/10, move 36/45, resize 30/35, edge-ends 15/18, waypoints 18/23, edge-label 2/6, container 4/20). Open: drop-target reparenting into containers and groups, edge label dragging, Ctrl-drag clone, double-click on waypoints and elbows, unsnapped positions with the grid off, gestures that change cells outside what they touch
- [~] M2-6 Shape library panel with search (data half done: `crates/library`, 39 entries of the General and UML palettes that Diagrove draws, search, entry to `ElementInit`; no panel; shapes not yet drawn are listed in 10-ui)
- [ ] M2-7 Format panel: style, text, arrangement
- [ ] M2-8 Label editing: plain and rich text, IME, clipboard (AR4)
- [~] M2-9 Layers, pages, groups, z-order, align and distribute (group, ungroup, to front, to back done; layers UI, forward and backward by one, align and distribute not)
- [~] M2-10 Copy and paste, including `.drawio` XML and images (format half done: `diagrove_compat_drawio::clipboard` encodes and decodes draw.io clipboard XML; no UI, no images, no HTML clipboard flavours; limits in 04-drawio-compat)
- [~] M2-11 Keyboard shortcuts matching draw.io defaults (done for every command that exists; table in 10-ui)
- [ ] M2-12 `.drawio` export and round-trip tests across the corpus (export, `diagrove convert` and the builder's round-trip tests done; Save in the editor done with browser checks of edited files; independent judging in `corpus/judge/roundtrip` pending)
- [~] M2-13 SVG and PNG export from the editor (engine done: `diagrove-export` with draw.io's export options, editable PNG and SVG written and read, `diagrove export`; checked against real draw.io; the editor's Export menu is not wired)
- [ ] M2-14 Accessibility baseline (RT4)

## M3 Collaboration

Exit: two browsers editing the same document converge, with accounts, permissions and
version history, on a single self-hosted binary.

First half, accounts and saving (D22 to D27, 08):

- [x] M3-1 Server skeleton: `diagrove-server` serves the editor and viewer, config by environment, health, version, security headers (axum on tokio; `crates/server/README.md`)
- [x] M3-2 `store`: Postgres through `sqlx`, migrations, the tables in 08 "Storage"; images content-addressed on disk (queries checked at run time by the integration tests, not at compile time; quotas used is a view)
- [x] M3-6 Identity and sessions: OIDC and GitHub OAuth with PKCE, state and nonce; verified email only; linking; signup modes; admin bootstrap from config; session cookie, CSRF; admin invites (invite mode admits invited emails, pending grantees and the admin list)
- [x] M3-7 Documents in personal spaces with versioned saves; roles, grants, pending grants, view and edit links; images
- [x] M3-15 Limits and admin: quotas, size caps, rate limits; admin users, disable, delete content, signup mode, blocked domains; audit log (rate limits in memory, one node assumed, CS3)
- [x] M3-16 Agent tokens (09 "Tokens"): the token routes and token authentication; the agent HTTP API and MCP endpoint stay M4
- [x] M3-17 Account export and deletion with a 30-day purge (hourly job; a test clock behind `DIAGROVE_TEST_CLOCK=1` on localhost only)
- [x] M3-18 Editor integration: sign-in menu, my and shared documents, open from and save to the server with conflict handling, share dialog, tokens page, account page; local files still work signed out (10-ui "Accounts"; built to the 08 amendments; the API it calls checked on dev 2026-12-21). Driven end to end against the real server on 2026-12-21: `crates/app/browser-tests/account-live.sh` (own Postgres 17, four fake OIDC providers), 21 of 21 on WebGPU and WebGL2, plus a pass by hand clicking each screen

Second half, co-editing:

Built to 08 "Sync protocol contract", "Presence" and "Version history" (M3-21) and the
fifth amendment. Order: M3-23 first; then the server (M3-3, M3-4, M3-9 to M3-11) and
the editor (M3-24) in parallel, with the judges (EV-19, EV-31) written from the
contract at the same time by other sessions (D18).

- [x] M3-23 Replica support for sync (`crates/replica`): the update check V1 to V7 as one function the server calls; writing the difference between the live state and a plain document as one change (for `PUT` and restore; elements matched by page key and id, passthrough changes as delete and create); reading an update's peers and whether it would be left pending; tests for each rule against honest replicas (undo, redo and imported files must pass) (2026-12-21: `crates/replica` sync.rs and diff.rs: `LiveDoc::check`, `diff_to`, `read_update`, `check_document`; per-rule tests plus honest proptest and corpus clients with undo and redo)
- [x] M3-3 Sync server: the two WebSocket routes and their checks before the upgrade, frames, handshake, acks and nacks, peers, close codes and keepalive; one task per live document under a Postgres advisory lock; the update log, snapshots, compaction and history trim (CS2 closed); loading and migrating; sealing before HTTP reads and `PUT` as a change (08 "Whole-document saves alongside live sessions"); shutdown; the fifth amendment's test routes (2026-12-21: `crates/server/src/sync`, migration 0004, `crates/store` sync.rs; per-document task under an advisory lock, log, compaction, trim, sealing, `PUT` as a change, shutdown, test storage and compact routes)
- [x] M3-4 Server validation: the order of checks on an update frame, `reject` with the reset and the retired peer; access changes reaching open sockets within 1 s (08 "Roles during a session") (2026-12-21: checks in the contract's order in the document task; grant, link, token, session, admin and clock changes re-check open sockets before the HTTP reply)
- [x] M3-5 Presence: participants, colours, `presence`, `join`, `leave`, rate and coalescing on the server; cursors, selections and follow mode in the editor (with M3-24) (2026-12-21: server side only: participants and colours, `presence` with the field checks and 10 per second coalescing, `join`, `leave`; the editor side came with #3)
- [x] M3-9 Version history: kinds and sealing (A16), authors with agents marked, retention thinning in the hourly job (A12), the history routes and restore, `version_restored` in the audit (2026-12-21: `crates/server/src/history.rs` and `crates/store/src/history.rs`: the five routes, restore through the document task, thinning with the hourly purge, the cap removing the oldest versions not kept for life, authors merged forward)
- [x] M3-10 Images under sync: a document's image set from uploads and retained versions, recomputed on thinning and deletion (2026-12-21: migration 0005; each version records the images its text refers to, compressed pages included; the set is uploads plus those of retained versions, recomputed on every new version, thinning, the cap and deletion; orphans leave disk or S3; tested on both. Seventh amendment: migration 0006 records uploaders; a version admits only images one of its makers could read; `GET /api/links/{link}/images/{hash}`)
- [x] M3-11 Sync limits (A14): frame sizes, update and presence rates with backpressure, sockets per document and per user, the `SYNC` rate bucket, V6 and V7, read-only for everyone over the size cap or quota (2026-12-21: all rows of 08 "Limits"; presence frames rate-limited and dropped until M3-5 relays them)
- [x] M3-24 Editor sync client (`crates/app`): connect on opening a server document, the handshake, sending and acknowledging updates, the grace period and read-only state (A11), reconnect backoff, reset with a notice (A15), role changes, "Saved" from acks, presence drawing and follow mode, a history panel (list, name, restore); Ctrl+S waits for acks instead of a `PUT` on a live document; 10-ui gets a co-editing section first. Done 2026-12-21 (`crates/app/src/live`, 10-ui "Co-editing"): built and tested against a scripted stand-in written from 08 (22 unit tests; 10 browser checks with two people through the `sync_standin` example, WebGPU and WebGL2), not yet against the real server (M3-3, M3-4 in progress). A server without the sync route is detected by a plain `GET` of it and keeps `PUT` saves. The editor side of M3-5 (cursors, selections, follow mode) is in; its server side is not
- [x] M3-13 Builder's own convergence property tests and multi-client soak test (the independent check is EV-19) (2026-12-21: replica proptests with three honest clients and the corpus; `crates/server/tests/sync.rs` multi-client soak over real sockets, `DIAGROVE_SOAK_ROUNDS` for longer runs)
- [~] M3-14 Container image, backup and restore procedure: the image and compose stack are done (DP-8); backup and restore are deferred by the owner until the core product is done (2026-12-24, R11)
- [x] M3-25 Contract gap from EV-19: 08 "Peers" retires a peer whose update is rejected, but "Durable before acknowledged" covers acks only, so whether the retirement must be committed before the `reject` is sent (a peer retired just before a kill staying retired after the restart) is undecided; the judge does not depend on it (2026-12-24: decided yes; 08 "Durable before acknowledged" says so and the server commits the retirement before sending the frame)
- [x] M3-26 Exporter gap from EV-19: a file that is a bare `<mxGraphModel>` (no `mxfile` or `diagram` wrapper) is exported in the same form, which has no page name, so a rename never reaches the sealed text and 08's "import equals the live document" fails for it; C1 leaves such files out (`corpus/judge/roundtrip/mxfile-bare-model-root.drawio`) (2026-12-24: the exporter keeps the bare form only while the page has its default name, and otherwise writes an `mxfile` with one `diagram` carrying the name; the judge still leaves the file out)

Removed 2026-12-20: M3-8 folders and document browser (D24: personal spaces, no
folders); M3-12 Postgres backend (now the only backend, M3-2).

## M4 Agent API

Exit: an agent can create a diagram from a description, inspect it, and revise it, live
in a document a person has open.

- [x] M4-1 API tokens and scopes (built with accounts, M3-16)
- [x] M4-0 Contract: 09 "Agent API contract" (2026-12-24)
- [x] M4-2 HTTP API: pages, export; documents and import of `.drawio` are the 08 routes
- [x] M4-3 Read forms: outline 1, elements, image
- [x] M4-4 Edit operations and atomic batch on the live document
- [x] M4-5 Auto-layout operation: crate `layout` (layered, tree, grid) (AG2): `diagrove_layout::plan` returns `Move` and `SetWaypoints` operations; `diagrove layout` tries it on a file; examples in `crates/layout/demo`
- [x] M4-6 MCP server over the same operations (`/mcp`, streamable HTTP)
- [x] M4-7 Agent presence and attribution in history
- [ ] M4-8 Evaluate the outline format with real agents (AG3). Deferred by the owner on 2026-12-24 until Diagrove is used through AI MCP clients
- [x] M4-9 Independent judge `agentjudge` (12-evals A2, A3) (2026-12-24: built from 09 alone, `crates/agentjudge`, 119 cases in G1 to G8; proven on a reference stub with 90 seeded faults, each caught by a case of its group; its contract questions are in the pull request; run against the combined server at integration: 107 of 119 on first contact, 119 of 119 after one ruling on a page's `bounds`)

Not in M4: a "propose" mode (AG1), Excalidraw and Mermaid import, PDF export, undo of
one agent batch from the editor (AG4).

## M5 Mermaid

Exit: flowchart and sequence diagrams render from source as live blocks, edit
collaboratively, and detach to shapes.

- [x] M5-1 Decide parser approach and layout crate (MM1, MM2): hand-written parsers, our own compound layered layout, upstream 13.0.0 as the evals' oracle only (2026-12-24; contract in 06, skeleton crate `mermaid`, `diagrove mermaid`)
- [x] M5-2 Layered graph layout with compound graphs
- [x] M5-3 Flowchart parser and layout
- [x] M5-4 Sequence diagram parser and layout (2026-12-24: `crates/mermaid/src/sequence`, first round of the contract)
- [x] M5-5 Live block element, source editor panel, error display (contract 2026-12-25; core built 2026-12-25: `diagrove_mermaid::live` expands a block to its fitted, scaled diagram or its error element, memoised by source, drawn by `scene`; editor built 2026-12-25 in `crates/app`: Insert > Mermaid diagram and the shape panel entry, the block as one shape on the canvas (hit as its box, generated shapes never selected, aspect kept on resize unless Shift), the source panel with one `SpliceLabel` a change, caret kept under remote changes, bursts of typing as one undo step, the size rule, the last good diagram with an error badge while a source is refused, Save source, read-only; 10-ui "Mermaid blocks (M5-5)"; awaiting the judge, M5-11)
- [x] M5-6 Detach to shapes (the `Detach` operation: built 2026-12-25 in the replica, `diagrove apply`, `ops-schema` and the agent batch; editor 2026-12-25: "Detach to shapes" in the canvas's context menu and the Arrange menu, every selected block as one undo step, disabled while a selected source is refused; awaiting the judge, M5-11)
- [x] M5-7 `.drawio` export of live blocks with restorable source (06, "File form"; built 2026-12-25: the writer writes the file form, the reader gives the block back, files Diagrove wrote round-trip byte for byte in every layout; `diagrove mermaid --block`; awaiting the judge, M5-11)
- [x] M5-8 Class, state, ER (2026-12-26: contract in 06 "Contract (M5, third round)"; `crates/mermaid/src/{class,state,er}`; the judge passes 12244 of 12244)
- [x] M5-12 Judge for class, state and ER (12-evals M1 to M4 extended), in `mermaidjudge` (built 2026-12-26: 5179 cases about the three types, 12244 in all, 356 seeded faults; 12244 of 12244 against the build)
- [x] M5-9 Structure-only Mermaid export from native shapes (2026-12-27: contract in 06 "Contract (M5, fourth round)"; `diagrove_mermaid::export`, `diagrove to-mermaid`, "Export structure as Mermaid" in the editor's File menu; the judge passes 16614 of 16614)
- [x] M5-13 Judge for the export (12-evals M5), in `mermaidjudge` (built 2026-12-27: 4370 cases, 123 seeded faults; 16614 in all, 479 faults)
- [x] M5-10 Independent judge `mermaidjudge` (12-evals M1 to M3)
- [x] M5-11 Judge for live blocks (12-evals M4), in `mermaidjudge` (2026-12-25: 3335 cases, 73 seeded faults)

## M6 Excalidraw

Exit: typical Excalidraw scenes import with the right shapes, bindings and look.

First round (2026-12-28): import to 07 "Contract (M6, first round): import", built and
merged; the judge passes 8041 of 8041. Imported scenes are drawn with clean lines,
plain fills and a fallback font until M6-6 and M6-3. Not covered by tests: dropping a
file on the editor, and paste while a text field has the keyboard.

- [x] M6-1 Scene parser, including embedded SVG and PNG forms
- [x] M6-2 Element and style mapping
- [x] M6-3 Hand-drawn fonts with clear licences (EX2): Excalifont, Virgil, Cascadia
      Code, Nunito, Lilita One, Comic Shanns and Assistant shipped unmodified under
      `assets/fonts` (01-licensing); editor and viewer each grow by about 1.5 MB
- [x] M6-4 Best-effort export: `diagrove to-excalidraw` and the editor's "Export as
      Excalidraw", to 07 "Contract (M6, third round): export" with rulings 1 to 17;
      the judge passes 14522 of 14522 (2026-12-30). Shapes with no equivalent are
      rectangles until M6-9; edge routes and label formatting are not kept; bound text
      sizes are estimated. Not checked: opening an exported scene in Excalidraw itself
- [x] M6-5 Open in the editor and paste from the Excalidraw clipboard
- [x] M6-6 Sketch drawing: rough strokes and hatched fills for `sketch=1`, matching
      draw.io's own sketch output (EX1 settled 2026-12-28): judge folder 94 of 132
      strict, 128 tolerant. Open: `sketchStyle=comic` is drawn clean (draw.io draws it
      unseeded); thick, dashed and rotated rough strokes miss strict (rasteriser
      limit); four judge pages miss tolerant (`geom-tiny`, `import-stroke-styles`,
      `jiggle-invalid-values`, `mixed-image-next-to-sketch`); the editor and viewer
      build differs from the export build by under a pixel at hatch ends
- [x] M6-7 Independent judge for the import (evals X1, X3)
- [x] M6-8 Judge folder `corpus/judge/sketch` with draw.io references, written by a
      session that does not build the drawing
- [x] M6-9 Export shapes with no Excalidraw equivalent as images: to 07 "Contract
      (M6, fourth round): shapes as images" with rulings 1 to 12; a swimlane,
      cylinder, cloud or any other such shape is an SVG picture of itself in an image
      element, label included; the judge passes 15690 of 15690 (2026-12-30). Open:
      the label of such a shape cannot be edited in Excalidraw; `to-excalidraw` on a
      page nested some 200,000 parents deep does not finish in a minute (the scene
      itself grows with the square of the depth)
- [x] M6-10 Independent judge for the export (evals X4, X5) in
      `crates/excalidrawjudge`: 6481 cases, 286 seeded faults all caught. Points it
      found unsettled in the contract are kept out of its cases (its PR #69 lists them)

## M7 Release

- [ ] M7-1 Legal review of licensing and naming (L4)
- [ ] M7-2 Decide on publishing a stencil-pack artifact (L3)
- [x] M7-3 Install, upgrade and admin documentation: `docs/install.md`,
      `docs/upgrade.md`, `docs/admin.md`, checked against the code and a running
      stack (2026-12-30). Gaps it found, not fixed: no admin screen in the editor
      (admin work is HTTP calls); no route reads the audit log; removing an admin
      email does not demote; unblocking a domain does not re-enable accounts; stored
      admin settings win over the environment for good; the purge keeps the `users`
      row; several settings need a compose override; workspace version is 0.1.0
- [~] M7-4 Security review: second review done 2026-12-30; follow-up in progress
- [ ] M7-5 Public repository, release build, container image

## DP Deployment

Runbook: `docs/deploy.md`. Two private environments on the shared Coolify server:
development follows `main`, production follows `prod`, moved only by a version tag.

- [x] DP-1 Web image: editor at `/`, viewer at `/viewer/`, `/version.json`, nginx, Rust build capped at 4 cores (`Dockerfile`, `deploy/nginx.conf`)
- [x] DP-2 Coolify setup script: project, two environments, two applications, basic auth, resource caps; generated secrets kept on the operator's machine and in GitHub secrets (`deploy/coolify/setup.sh`)
- [x] DP-3 Promotion by version tag: commit must be on `main` with CI green; moves `prod` (`.github/workflows/promote.yml`)
- [x] DP-4 Smoke test after each deploy, both environments (`deploy/smoke.sh`, `.github/workflows/deploy-smoke.yml`)
- [x] DP-5 Run the setup script against Coolify (2026-12-20): development and production applications, basic auth on, GitHub smoke secrets set
- [x] DP-6 First production release, `v0.1.0` (2026-12-20, commit `048e1cb`): promotion workflow moved `prod`, Coolify deployed it, smoke test passed from GitHub (direct to the server) and through Cloudflare by hand
- [x] DP-7 Run the editor's browser tests against diagrove-dev after each deploy: `crates/app/browser-tests/deployed.mjs`, a second job of `deploy-smoke.yml` after the smoke test (public mode only), headless Chromium from Playwright on WebGL2 (SwiftShader), straight to the server with the certificate pinned as the smoke test does; signed out only (sign-in routes aborted): editor loads with the deployed commit, sign-in menu has GitHub and Google, a sample opens, an arrow key edits it, Ctrl+S downloads the edited `.drawio`, and a view link opens read-only when the `DIAGROVE_DEV_VIEW_LINK` repository variable names one (not set yet). Trial run on a runner 2026-12-21: 6 of 6
- [x] DP-8 M3 accounts on Coolify as one Docker Compose stack per environment (D28): `docker-compose.yml` with the server, Postgres 17, SeaweedFS and Valkey, internal-only except the server; named volumes; the dev and prod apps switched to the compose build; configuration and OAuth client secrets in Coolify's environment variables; smoke test covers `/healthz` with the database and the sign-in page. The separate Coolify databases from the first version are removed. Backups deferred (R11). Prepared 2026-12-20 (PR #36): `docker-compose.yml` (server, `postgres:17`, `chrislusf/seaweedfs:4.58` with its bucket created at start, `valkey/valkey:9.2.2-alpine`; named volumes, per-service limits, only the server exposed), `docker-compose.override.yml` for local use, `.env.example`, self-hosting without SeaweedFS and Valkey; `deploy/coolify/docker-compose.basic-auth.yml` adds basic auth as a Traefik label (Coolify ignores its own basic-auth setting for compose apps); `deploy/coolify/setup.sh` moves an environment between `web` (today), `compose` (`--switch`) and `public` (`--public`, DP-10) and back (`--rollback`), idempotent; smoke test `--mode`. The full stack ran locally with the server from PR #38 (healthz with the database, 503 without, providers, 401 signed out, the whole smoke test in `public` mode); a redeploy recreates only the server. Done 2026-12-21: dev and prod run the stack (`--switch`, then `--public`)
- [x] M3-20 Server and judge to 08's fourth amendment: dead tokens ignored on public routes; token create, rename, delete and grant reading as amended; the judge decides those 26 cases (one of them, deleting the only admin, stays undecided by design) and quotes the values in the `env` file it writes
- [x] M3-21 Sync contract in 08 (written 2026-12-21, merged in #49: 08 "Sync protocol contract", "Presence", "Version history", fifth amendment; EV-19 and EV-31 in 12-evals; A10 to A17; CS2, CS3 closed): WebSocket messages, state vectors and updates, persistence of the update log and compaction (CS2), permission and invariant checks, reconnect and the read-only grace period (A3), presence messages, version history and restore, limits; before M3-3 and EV-19
- [x] M3-22 Stack overflow seen once in CI in `random_operations_keep_the_document_valid` (`crates/replica/tests/properties.rs`, PR #44's run; a rerun passed, 3000 local cases did not reproduce it): find the deep recursion and bound it
- [x] M3-19 Server: optional S3 image storage and Valkey rate-limit counters (08 `DIAGROVE_S3_*`, `DIAGROVE_REDIS_URL`), after M3-1 to M3-17 merge
- [x] DP-9 OAuth apps and admin: GitHub OAuth apps and a Google OAuth client for development and production (consent screen with the home, privacy and terms pages, published 2026-12-21); secrets only in the deployment's environment; the maintainer as admin on both
- [x] DP-10 Switch over: dev drops basic auth and runs invite only with an allow-list; prod drops basic auth and runs open signup (D23), after DP-8 and the judge's S1 to S6 pass against dev. Done 2026-12-21: dev public with invite only, prod public with open signup on `v0.2.0`, smoke tests green; the judge's first full run came the same day (EV-30)
- [ ] DP-11 Upgrade test that loads production documents into development before promotion
- [~] DP-12 Security review of the internet-facing server (08 "Security", R10): review done 2026-12-21; nothing critical; the one high finding (one account could fill the shared disk through version history and token saves) and three medium findings (client address behind Cloudflare, raw link documents rendered as HTML, export built in memory) fixed and deployed to development; production gets them with the next release. Open: the remaining low-severity hardening items
- [ ] M3-25 `replicas_converge` fails in a 3000-case release run: after an undo that follows a remote delivery, a replica's document no longer validates; also on `main` before M3-22 (found 2026-12-21 by the M3-22 work)
- [x] DP-13 CI minutes: the private repository ran out of GitHub Actions minutes on 2026-12-21; resolved by the public release
- [x] EV-33 Flaky in CI only: `the_control_passes_every_case` (`crates/syncjudge/tests/seeded.rs`) failed on the C13 case "images count at the seal that takes the owner over the quota" (main `1b7f57d` once, PR #14 three times). Cause: the judge's client spent over 45 s in a debug build making one 60 kB label, the socket silent meanwhile, and the reference stub closed it 4408 as 08 "Close codes" says. Fixed 2026-12-23: thirty 2 kB labels instead (under a second)
- [x] EV-32 Flaky: `every_seeded_fault_is_caught` in `crates/authjudge/tests/seeded.rs` failed once in CI because a stub port was already in use (PR #48's run); fixed: seeded runs bind the stub and both providers to port 0 and serve on those listeners, so no port is let go between choosing and binding it. With it, the judge's HTTP client decodes chunked bodies per RFC 9112 (trailers, then the final CRLF) instead of hanging on a kept-alive connection, and fails a request after 120 s without a complete answer

## EV Evals and verification

Cross-cutting. Spec: `docs/specs/12-evals.md` (arrives with EV-1). Rules: D17 to D21 in
[00-overview](docs/specs/00-overview.md). Pull requests are merged by the main session
after it reruns the scorecard itself on the branch combined with `main`.

- [x] EV-1 Eval spec as a verification plan covering every stage
- [x] EV-2 Strict graded diff, text scored separately (replaces M1-34)
- [x] EV-3 Seeded-defect suite that the diff must catch
- [x] EV-4 Known-failures list so CI blocks only new regressions
- [x] EV-5 Scorecard command with history, and side-by-side gallery
- [x] EV-6 Judging files for HTML labels (`corpus/judge/labels`)
- [x] EV-7 Independently authored judging files for existing shapes and edges
- [x] EV-8 External corpus grown to about 300 files
- [x] EV-9 Feature census over the external corpus (`eval/census.tsv`)
- [x] EV-10 Crash and hang gate over the external corpus
- [~] EV-12 Fuzzing and property tests for the parsers and pipeline (was M1-31)
- [x] EV-15 Early fixtures for later stages: Mermaid examples, agent tasks, round-trip samples
- [x] EV-11 Feature inventory from upstream source (`eval/features.tsv`, was M0-14)
- [x] EV-13 Performance baselines at 100, 1,000 and 5,000 cells, and bundle size (`eval/perf/`)
- [x] EV-14 Determinism across macOS, Linux and WASM (`eval/determinism/`; x86-64 Linux verified under emulation and by CI)
- [ ] EV-16 Owner sets viewer-stage thresholds from the first baseline (D20)
- [ ] EV-17 Fix renderer for files on the known-failures list
- [ ] EV-22 Bound memory: a 1 MB label uses about 1 GB; page size is capped per side, not by area
- [ ] EV-23 Investigate external pages reported as "no visible content" that contain cells
- [ ] EV-24 Tag label glyphs apart from label backgrounds and borders for text scoring
- [ ] EV-25 Seeded defect not caught: a one-letter text change
- [ ] EV-26 Reference container resolves monospace to a GPL-family font; choose a bundled monospace and align the container
- [ ] EV-18 Editor stage: round trip through real draw.io, interaction tests. Done: unedited round trip (`diagrove roundtrip`, 150 judging files in `corpus/judge/roundtrip`, seeded-loss test, scorecard row); edited-document round trip against draw.io's own result (`diagrove edits`, 286 cases in `corpus/judge/edits`, expected files rebuilt by `scripts/reference/edit.sh`, seeded faulty editors as a permanent test, scorecard row), which is E6 and the model level of E3; pointer interactions against draw.io's own result (`diagrove interactions`, 189 cases in `corpus/judge/interact` across nine areas, expected files from real mouse and key events by `scripts/reference/interact.sh`, five seeded faulty editors and a control as a permanent test), which is gesture-level E3. Open: a scorecard row for `diagrove interactions`, the state and picture checks of E4 (what the editor shows during a gesture, undo depth, the selection), and EV-27 to EV-29
- [ ] EV-27 E6 by rule: scripts that name their target by rule, applied to the round-trip judging files, with draw.io's result from the same driver (removes the fixed-case limit)
- [ ] EV-28 E6 undo and reopen checks: undoing a script restores the export byte for byte; the output reimports to the exported model (needs an undo command and a model dump from the editor)
- [x] EV-29 Decided 2026-12-17 by the owner: Diagrove follows draw.io wherever 03-document-model differed from it (freed edge ends at the route's end on the outline, edges kept under the common ancestor of their ends, parents growing, ungroup of a drawn container, fold with alternate bounds, style key order); the edit judge's coordinate tolerance stays 1e-6. Rules in 03 under "Structural edits follow draw.io"
- [x] EV-30 Accounts and permissions: independent black-box suite S1 to S6 (12-evals) with fake identity providers and seeded faulty servers. Done: `diagrove-authjudge` (`crates/authjudge`), 1119 cases against 08 as amended three times on 2026-12-20, fake OIDC and GitHub-like providers, a reference stub with 56 seeded faults (control passes, every fault caught; permanent test). First run against the server 2026-12-21 (main `1adb56a`, local Postgres): 1093 of 1119 pass, 0 fail, 26 not judged where the contract was silent; those settled by 08's fourth amendment (M3-20)
- [x] EV-19 Collaboration stage, protocol judge (`crates/syncjudge`, 12-evals C1 to C11): randomised convergence runs through a fault proxy with server kills, scripted merge pairs, handshake and close codes, refused updates never landing, access changes, presence, limits, saves alongside live sessions, history; a reference stub with seeded faults; written from 08 alone. Written 2026-12-21: `diagrove-syncjudge`, cases in C1 to C11 (four not judged where 08 does not say), a fault proxy per client, kills and restarts with `--server-cmd`, a reference stub with 46 seeded faults (control passes, every fault caught; permanent test). C13 added for 08 "Images (M3-10)": 15 cases (four not judged), ten more seeded faults; to 08's seventh amendment: 19 cases, none not judged, twenty seeded faults for C13
- [x] EV-31 Collaboration stage, editor judge (12-evals C12): the built editor in a browser against a scripted sync server written from 08. Built in `crates/editorjudge` (2026-12-21): 19 cases (20 with `--long`), proven on a reference client with 22 seeded faults; runs against any built editor directory; to run against the editor's sync client (M3-24) when it lands
- [ ] EV-20 Agent API stage: agent task evals
- [ ] EV-21 Mermaid stage: conformance against the fixture set

## Open questions

IDs refer to the "Open questions" sections of the specs.

| ID | Question | Needed by | Spec |
|---|---|---|---|
| L2 | Third-party code bundled upstream | M0 | 01 |
| RT2 | Font stand-ins and metric compatibility | M0 | 05 |
| DC1 | Full style-key list | M0 | 04 |
| RT1 | Shaping, font and raster libraries | M1 | 05 |
| AR2 | CPU rasteriser; shared tessellation | M1 | 02 |
| DC2 | HTML constructs seen in real files | M1 | 04 |
| RT3 | Port upstream's non-HTML text path first | M1 | 05 |
| TP1 | Diff thresholds | M1 | 11 |
| TP2 | Storage for reference renders | M1 | 11 |
| DC3 | Math labels | after M1 | 04 |
| AR4, RT4 | Text input and accessibility on a canvas UI | M2 | 02, 05 |
| AG1, AG2, AG3 | Propose mode; layout engine; outline format | M4 | 09 |
| MM1 to MM4 | Mermaid parser, layout, theming, upstream tracking | M5 | 06 |
| EX1, EX2 | Sketch renderer target; hand-drawn fonts | M6 | 07 |
| L3, L4 | Stencil-pack artifact; legal review | M7 | 01 |

## Risks

| ID | Risk | Impact | Mitigation |
|---|---|---|---|
| R1 | Scope: a renderer at mxGraph parity, a Mermaid port and a collaborative editor are each large | Project stalls before anything is usable | M1 is useful alone (viewer, CLI converter); milestones ship independently |
| R2 | Text parity: draw.io relies on browser HTML layout and local fonts | Parity number plateaus on text | Fixed reference fonts; score text separately; measure real HTML usage before building |
| R3 | Stencil terms are restrictive and could change | Cannot bundle shapes; a term change could affect use | Stencils stay out of the repository; editor works without them; pinned commit |
| R4 | Model tension between clean CRDT design and lossless draw.io superset | Rework after M1 | Passthrough design from the start; round-trip tests on every corpus file |
| R5 | Upstream drift: draw.io and Mermaid keep changing | Parity and syntax support decay | Pinned versions; scheduled re-pin with full reference regeneration |
| R6 | Canvas-only Rust UI: IME, clipboard, accessibility | Editor is unusable for some users | Decide approach in M2 before building panels; hidden input element for IME |
| R7 | WASM bundle size with fonts, shaping and stencils | Slow first load | Lazy-load fonts and stencil packs; size budget in CI |
| R8 | Trademark: naming or wording that implies affiliation | Takedown or rename | Naming rules in 01-licensing R5; legal review before release |
| R9 | Public service with open signup before a legal review (accepted 2026-12-20); privacy policy and terms added 2026-12-21; renamed from Tessera to Diagrove on 2026-12-21 after a name check | Possible legal exposure for collecting emails | Legal review before promoting the hosted instance |
| R10 | Internet-facing server with accounts on a shared host | Account data or documents exposed | Contract-level judge (EV-30), rate limits and audit (08), DP-12 security review, resource caps, nothing secret in the repository |
| R11 | No database or image backups, on a public service with open signup (decided 2026-12-20; the privacy policy and terms say so) | A bad migration, mistaken delete or lost server loses every user's diagrams | Revisit before advertising Diagrove; the compose stack keeps data on named volumes; DP-11 upgrade test before promotion |

## Change log

| Date | Change |
|---|---|
| 2026-12-27 | M5-9 and M5-13 integrated: export of native shapes to a flowchart source (`crates/mermaid/src/export`, `diagrove to-mermaid`), the editor's File menu entry, and stage M5 of `mermaidjudge` (4370 cases). The contract gained "Settled before integration": live blocks and shapes below label shapes, references and control characters, links with marks of two kinds written with the end mark alone (upstream reads no other form), what the read-back does not cover. The flowchart parser reads a quoted text ending in `=`. Judge 16614 of 16614; workspace tests 1002 passed; scorecard 546 pages, no regressions; browser tests export 6, mermaid 16, edit 14, live 10 on both renderers. |
| 2026-12-27 | M5-9 started: 06 gains "Contract (M5, fourth round): export of native shapes" (`diagrove to-mermaid`, node and group naming, text and escaping, shape and link tables, what holds on reading the source back); stub `diagrove_mermaid::export` and the command; M5-13 added for its judge. |
| 2026-12-28 | M6 started: 07 gains "Contract (M6, first round): import"; stub crate `excalidraw` and `diagrove from-excalidraw`; M6-5 widened to opening files in the editor; M6-6 (sketch drawing) and M6-7 (judge) added |
| 2026-12-28 | M6 import merged: crate `excalidraw`, `diagrove from-excalidraw`, opening and pasting scenes in the editor, judge `excalidrawjudge` (8041 of 8041 on the second run; first run 6024, from control characters kept in `excalidrawId` and `link` by the import and a seed boundary in the judge); rulings 1 to 23 in 07 |
| 2026-12-28 | M6 second round started: sketch drawing (M6-6) and its judge folder (M6-8). EX1 settled: the target is draw.io's sketch output for the same file, as for every other feature (D6); how close an imported scene looks to Excalidraw's own rendering follows from that and is not a separate target |
| 2026-12-28 | M6-3 merged: seven font families shipped byte-identical to upstream with their licences (owner approved the download 2026-12-28); WOFF2 read through the `wuff` crate (MIT); scorecard unchanged. Open: static files grew 3.05 MB because editor and viewer each embed the fonts; serving them as files fetched on first use is not built. Cascadia Code's in-file licence field opens with Microsoft's general wording before stating OFL 1.1; shipped, recorded in 01-licensing |
| 2026-12-28 | M6-6 and M6-8 merged: crate `rough` (port of rough.js, MIT) and the sketch hook in the scene; judge folder `corpus/judge/sketch` (132 pages, 3 unstable comic pages set aside) went from 1 to 94 strict and 128 tolerant; no regressions on 582 existing pages |
| 2026-12-26 | M5-8 integration: #40 state diagram, #41 class and ER diagrams, #42 judge, combined. The judge against the build: 12240 of 12244 on first contact, 12244 of 12244 after one fix by each builder (a composite's descriptions drawn; an unclosed quote refused) and one ruling (a state's descriptions as one part per description or one part with a line each). A live block now scales `startSize` and the `spacing` keys with its diagram (06, "Settled before integration"). Workspace tests, viewer scorecard (546 pages, no regressions) and the editor's browser tests pass on the combination. |
| 2026-12-26 | M5-8, state diagram. `crates/mermaid/src/state`: a hand-written parser (start and end ids, texts and descriptions, choice, fork and join, nested composites, both note forms, `classDef`, `class`, `:::` and `style`; concurrent regions, floating notes, Markdown strings and nesting past 64 refused with their line) and a layout on `graphlayout::compound` (composites as containers, notes kept on their side by placing a state with its notes as one box, bars across the direction). Own code, nothing ported. A 1 MB source: structure in 0.4 s, drawn in 4 s (debug build). |
| 2026-12-26 | M5-8, class and ER diagrams (builder). `crates/mermaid/src/class` and `er`: hand-written line parsers to the third-round structures (members with visibility, classifiers and generics, annotations, relations with ends and cardinalities, namespaces, notes; entities with attributes, keys and comments, the four cardinalities at each end; `classDef`, `cssClass`/`class`, `:::` and `style`; what is read and ignored, and what is refused), and layouts on `graphlayout::compound`: a class and an entity are a `swimlane` with a row per member or attribute, a namespace a container, a note joined to its class, cardinality texts beside the ends, the named arrows. 48 new tests (structure, layout rules on generated diagrams in the four directions, byte-identical files, 1 MB in time, no panic on random text); a live block holds both types. Open: in a scaled live block the head height (`startSize`), arrow sizes and spacing keep their natural size, because `live` scales font sizes only; underlined (static) members are not drawn underlined by the renderer yet. |
| 2026-12-26 | M5-12: the judge for class, state and ER diagrams, in `mermaidjudge`, from 06 "Contract (M5, third round)" alone. 5179 cases (M1 226, M2 2166 in 41 areas, M3 315, M4 2472) on 226 new sources with upstream 13.0.0's structures; 18 sources stand on the contract alone where upstream refuses or reads otherwise (`contract-only.json`). The stub reads and lays out the three types; 161 more seeded faults, 354 in all, each caught. `--only third` and `--only earlier` part the cases. The five sources that asked for the three types as "another type" are retired with 16 cases; the other 6631 earlier cases are unchanged and a new area `l-lengths` (the six style lengths that scale with a block, settled 2026-12-26) adds 434 to them: 7065 of 7065 against `main`, 12244 of 12244 against the stub. The oracle adapter `scripts/reference/mermaid/structure.mjs` was extended for the three types. |
| 2026-12-26 | M5-12: the judge for class, state and ER diagrams, in `mermaidjudge`, from 06 "Contract (M5, third round)" alone. 5179 cases (M1 226, M2 2166 in 41 areas, M3 315, M4 2472) on 226 new sources with upstream 13.0.0's structures; 18 sources stand on the contract alone where upstream refuses or reads otherwise (`contract-only.json`). The stub reads and lays out the three types; 163 more seeded faults, 356 in all, each caught. `--only third` and `--only earlier` part the cases. The five sources that asked for the three types as "another type" are retired with 16 cases; the other 6631 earlier cases are unchanged and a new area `l-lengths` (the six style lengths that scale with a block, settled 2026-12-26) adds 434 to them: 7065 of 7065 against `main`, 12244 of 12244 against the stub. The oracle adapter `scripts/reference/mermaid/structure.mjs` was extended for the three types. |
| 2026-12-26 | Third-round Mermaid contract (06): class, state and ER diagrams. Structures, roles and layout guarantees for the three types; structure types in `crates/mermaid/src/structure.rs`, refusing stubs in `class/`, `state/` and `er/` so the types stay refused until built. CI lint fixed for Rust 1.101 (#38). Disk rule for sessions: one shared build folder, worktrees and the build folder removed after each round. |
| 2026-12-25 | Live blocks integrated (core, editor, judge). Judge 6371 of 6647 on first contact: the source attribute was written last (180 cases) and detached shapes of nested subgraphs were out of order (2), both fixed in the core; the judge took 12 as an edge's default font size (ruled 11) and counted a clean refusal of an oversized picture as a crash, both fixed in the judge. 6647 of 6647 after. Workspace tests 856 passed; scorecard unchanged; editor browser tests 16, 14 and 10 on both renderers. |
| 2026-12-25 | M5-5 to M5-7, core of live blocks. `diagrove_mermaid::live`: `expand` gives a page with each block's diagram under it, fitted to the block's box (scale `min(w/nw, h/nh)`, centred, font sizes scaled), with roles and page-unique IDs, an error element for a refused source or one over 100,000 bytes, and one scan for a page without blocks; diagrams are memoised by source. `scene::build` draws the expansion and never the source; `compat-drawio` writes the file form and reads it back (generated cells dropped, edges re-pointed to the block), and a file Diagrove wrote round-trips byte for byte in every layout and encoding. `Op::Detach` in the replica, `diagrove apply`, `ops-schema` and the agent batch; `diagrove mermaid --block`. 100 blocks of 100,000 bytes expand in 8 to 10 s cold and under 0.5 s again (release build; limit 30 s). Open: the editor's part (source panel, canvas, menus) and the judge (M5-11); `crates/agentjudge` needs one match arm for `Detach`. |
| 2026-12-25 | M5-11: the judge for live blocks, M4 of 12-evals, in `mermaidjudge`. 3335 cases in 25 areas, written from 06 "Contract (M5, second round)" and the commands' help alone: the fit rule at fifteen boxes for each of 12 new sources (`corpus/judge/mermaid/live`) and one box for each of the first round's 290, refused sources and the 100,000 byte limit, the file form and its reading, round trips by bytes, `mermaid --block`, the ordinary operations, `Detach` and its refusals, pictures by PNG pixels, odd files, the bad sources of M3 as blocks, and pages of 100 large blocks within 30 s. Files with blocks are read and written by the judge's own reader, not `compat-drawio`. The reference stub gained `--block`, `convert`, `apply` and `export`, and 73 seeded faults, each caught (193 faults and 6647 cases in all; M1 to M3 unchanged). Against `main`, where the live-block functions are stubs: 309 of 3335; the integrator runs it against the builders' work. Contract questions are in the pull request. |
| 2026-12-24 | M5-2, M5-3: Mermaid flowchart. `diagrove_layout::compound` is a compound layered layout over plain geometry (clusters, direction, minimum edge length, routes through the dummies of long edges); `diagrove-mermaid`'s flowchart parser follows upstream 13.0.0's reading of the source and its layout writes shapes, containers and connected edges with roles. Own code throughout, nothing ported. |
| 2026-12-24 | M5-4: the sequence diagram in `crates/mermaid/src/sequence`. A hand-written parser to the contract's structure (participants and actors, boxes, autonumber, the ten arrows with `+` and `-`, notes, activations, the seven block kinds nested; `create`, `destroy`, `link`, `links`, `properties` refused as unsupported with their line) and a layout to one page of plain draw.io shapes and edges with roles, which draw.io and Diagrove draw alike. Tests on structures, refusals, the layout rules over generated diagrams, determinism and 1 MB sources; four renders in `crates/mermaid/demo`. Readings taken where the contract is silent are listed in the pull request. |
| 2026-12-24 | M5-10: the independent judge `mermaidjudge` (`crates/mermaidjudge`, sources in `corpus/judge/mermaid`, the oracle in `scripts/reference/mermaid`). 412 sources written for it (186 flowcharts, 104 sequence diagrams, 68 invalid, 54 unsupported); expected structures from upstream Mermaid 13.0.0 run in a container pinned by digest and lock file, committed. 3312 cases (M1 290, M2 2685, M3 337), each citing the sentence of 06 it checks. Proven on a reference implementation in the crate and 120 seeded faults, each caught by a case of its group. Not yet run against `diagrove mermaid`, which refuses both types until the builders merge; the integrator runs it then. Contract questions (where upstream's model differs from the contract's wording, upstream types the shared reader does not list, readings of the layout rules) are listed in the pull request. |
| 2026-12-24 | M4-8 (outline evaluated with real agents) deferred by the owner until Diagrove is used through AI MCP clients. CI on main failed after #31 in `mermaidjudge`'s own control test: its debug-build reference stub did not answer four 1 MB sources within 5 s on the CI runner; the control test no longer fails on the stub running out of time (the product's timing is judged by the release run, 3312 of 3312). |
| 2026-12-24 | M5 integration: #30 flowchart and compound layout, #28 sequence diagram, #29 judge combined. `mermaidjudge` against the real command line: 3268 of 3312 on first contact (every layout case passing); the failures were 14 diagram types missing from the shared reader's list (added), 28 flowchart structures where the parser followed upstream on subgraph membership, member order and generated ids (ruled for the contract; fixed by the builder), a bare `click` accepted, and a 1 MB one-line source taking 14.6 s (a rescan per statement; now 0.36 s). After the fixes 3312 of 3312. 06 gains "Settled at integration"; the link-length rule now reads "a link of length n spans at least n rank gaps". Open: themes, Markdown strings, `@{ shape }`, icons, text wrapping in sequence diagrams, `autonumber` start and step, curved edges. |
| 2026-12-24 | M4 sessions archived; development runs main with the agent API (`85a5b07`), production stays on v0.4.0. M5 started: 06 gains "Contract (M5, first round)" (structure JSON for flowcharts and sequence diagrams, roles on generated elements, layout rules, bad-source rules; MM1 and MM2 closed, MM3 and MM4 answered for now, MM5 opened), crate `mermaid` as a skeleton (shared types, source reader, both diagram types refusing) and `diagrove mermaid`. 12-evals: the Mermaid stage is being built, judged by `mermaidjudge`. |
| 2026-12-24 | M4 integration: #23 layout, #24 server and MCP, #25 judge combined. The judge against the real server: 107 of 119 on first contact, the 11 failures all one disagreement (the server counted strokes and label overflow in a page's `bounds`, the judge the element boxes); ruled for element boxes of visible elements, server changed, 119 of 119. The batch route now finds the page for `Layout` by key (`plan_page`), since `plan` misses imported pages with an empty or repeated id. 09 gains "Settled at integration" (boxes, pictures, query values, order of checks and limits on a batch, layout readings, presence, audit, MCP arguments) and AG5 (long edges after a layout are straight and may cross a shape). Follow-ups: `diagrove ops-schema` does not yet include `Layout` (the server's schema does); the quadratic text diff remains for long labels written by a whole-document save or a restore (`crates/replica/src/diff.rs`); the judge does not exercise `quota_exceeded` on a batch or a token's own rate bucket. |
| 2026-12-24 | M4-2, M4-3, M4-4, M4-6, M4-7: the server side of the agent API (09 "Agent API contract"), in `crates/server/src/agent` and the document task. Live reads without sealing (pages, `outline 1`, elements, PNG and SVG pictures, export) with `X-Diagrove-State`; `POST /api/documents/{id}/ops` applies a batch atomically as one update from a peer issued to the caller, validated, stored before the answer and broadcast; refusal codes, `if_state`, limits, the save bucket and an audit row (`ops_applied`); a token that writes is listed in presence as an agent until 30 s after its last batch, and the sealed version names it; `/mcp` (streamable HTTP, revision 2025-06-18, stateless, bearer token only) offers the eight tools. `Layout` operations call `diagrove_layout`. Found on the way: `SetLabel` searches for the smallest text edit in time quadratic in the difference, so a megabyte label held the document's task for minutes; the batch route now writes a long label as one splice of the part that differs (the same fix is owed where a whole-document save or a restore writes a long label, `crates/replica/src/diff.rs`). Points the contract leaves open are listed in the pull request. |
| 2026-12-24 | Viewer round merged (#16 judging files: 247 new pages in five folders; #17 edges; #18 paint; #20 shapes, perimeters, containers, images). Owner's merge check on each PR combined with main: no judging page regressed, known failures only, round trip 150 / 150, edits 286 / 286. Found on the way and fixed in #19: the sync validator refused an honest update that wrote a negative width or height, which a `.drawio` file may carry (08 V2, eighth amendment). M4 contract written (09). Follow-ups: `scripts/reference/render.sh` names its compose project `diagrove-reference` while the running containers are `tessera-reference-*`, so sessions bypassed the script; the server test `export_streams_and_is_rate_limited` failed once under load and passed alone (timing); the tile test in `crates/app` was loosened at scale 1 (thin curves differ slightly by tile offset, a renderer fix is owed); two copies of the rounded-polygon port (`shapes/rounding.rs`, `shapes/canvas.rs`) should be folded into one. |
| 2026-12-24 | M1-9 paint (part of EV-17): gradient fills (linear in four directions, radial), cell shadows with draw.io's offset, blur, colour and bounding box, rounded polygon corners, glass, `linecap` / `linejoin` / `miterlimit`, stroke width and dash scaling rules, CSS colour forms, in the PNG and SVG backends. New modules `scene/paint.rs`, `render/raster.rs`, `render/svg_paint.rs`, `shapes/rounding.rs`, `style/css.rs`; `Item` and `Stroke` gained fields and `Default`. Ellipses and rounded corners are cut as the reference rasteriser cuts them. On main at 7387c04: unit 260 / 271 (was 243 / 252), feature 7 / 8 (was 5), judge shapes 23 / 61 (was 19), judge paint 8 / 43 (was 3). An exact-coverage rasteriser was tried and dropped: it scored worse than supersampling. |
| 2026-12-24 | Viewer edges (M1-18, M1-20, M1-21, M1-33): the full arrowhead set, curved and bezier edges, line jumps, the edge shapes other than the connector, edge label position along and across the route, label cells attached to edges, plain-text edge labels placed as draw.io's SVG text, edges that end on edges. 104 unit corpus files added. |
| 2026-12-24 | v0.4.0 released to production: live co-editing, presence, version history and images under sync (migrations 0004 to 0006). M3-25 decided and built (a peer's retirement is committed before its `reject` is sent). M3-26 fixed (a renamed bare `<mxGraphModel>` file is written as an `mxfile`). The first production build failed when two image stages unpacked one crate into the shared cargo cache at once; a redeploy of the same commit went through, and the cache mounts are now locked. Owner's decision: backups (M3-14, R11) wait until the core product is done. |
| 2026-12-25 | Live-block contract (06, second round): one shape per block, source in the label, shapes derived in `scene` and in the `.drawio` writer, scale to fit, `Detach` operation. `compound` layout moved to the new crate `graphlayout` so `scene` can use `mermaid` without a cycle. Fixed a style bug CI found (removing the last key of `a=1;` left a state that a file does not read back). |
| 2026-12-21 | EV-19 row C13 (12-evals): 08 "Images (M3-10)" judged by `diagrove-syncjudge`, 15 cases on image sets, thinning, deletion, access, uploads and quota; ten more seeded faults; four cases not judged where 08 is silent |
| 2026-12-21 | EV-19 protocol judge built (`crates/syncjudge`, 12-evals C1 to C11): black-box over HTTP and the WebSocket, randomised runs through a fault proxy per client with kills and restarts, scripted merge pairs, the handshake, V1 to V7, roles, presence, limits, saves and history; a reference stub with 46 seeded faults; four cases not judged where 08 is silent; not yet run against the server |
| 2026-12-21 | EV-31 editor judge built (`crates/editorjudge`, 12-evals C12): a scripted sync server written from 08 (Rust on `std::net`, real Loro updates through `diagrove-replica`, control routes for the script) and 19 browser cases (20 with `--long`) that run against any built editor directory; a reference client passes all of them and each of its 22 seeded faults fails at least one. Cases 08 and 10-ui do not decide (others' cursors and follow mode, the history panel, Ctrl+S feedback, notice wording) are listed as not judged. Not yet run against the editor's sync client (M3-24). |
| 2026-12-21 | M3-24 editor sync client (`crates/app/src/live`): live editing over the sync socket to 08, presence and follow mode, a version history window; 10-ui "Co-editing" written first, with the contract questions the client settled narrowly. Tested against a scripted stand-in (unit tests and a two-person browser check), not yet the real server. |
| 2026-12-21 | Public release: renamed from Tessera to Diagrove after a name check (crates, binaries, `DIAGROVE_*` settings, headers, the session cookie, `dgv_` token prefix; the compose file takes the database user and name from `POSTGRES_USER` and `POSTGRES_DB` so existing databases keep theirs); instance-specific URLs, IDs and the certificate pin moved to repository variables and setup-script settings; deployment guide made generic; SECURITY.md and CONTRIBUTING.md added; published as a new repository with a fresh history. |
| 2026-12-21 | M3 round: #47 and #46 (08 fourth amendment in server and judge; judge 1121 of 1121 against the combined server, none undecided; again on #51), #50 (M3-18 editor screens against the real server, six editor fixes), #52 (DP-7 signed-out browser checks on dev), #49 (M3-21 sync contract, A10 to A17), #53 (M3-22 edge-parent cycle fixed), #48 (DP-12 review), #51 (M3-19 S3 images and Valkey counters; dev now runs with both, its account kept across the redeploy). The development smoke test passed when run by hand on `94a0941` while CI minutes were exhausted (DP-13). Added M3-25, DP-13, EV-32. Note for A12: F1 argues for counting or capping version history rather than leaving it outside the quota. |
| 2026-12-21 | M3-21 sync contract written (docs only): 08 "Sync protocol contract" (routes and checks before the upgrade, frames with binary Loro updates and JSON control, handshake by version vectors, acks and gap nacks, validation V1 to V7, server-issued peers, roles changing mid-session, close codes, reconnect and the 10 s grace, `PUT` alongside live sessions with `.drawio` authoritative, persistence and compaction, single node, images, limits), "Presence", "Version history"; fifth amendment of the HTTP contract (sync and history routes, test storage and compact routes, `busy`, `SYNC` bucket, `version_restored`). CS2 and CS3 closed; assumptions A10 to A17 for the owner. 12-evals: EV-19 (C1 to C11) and EV-31 (C12). M3 second half re-planned: M3-23 and M3-24 added, M3-3 to M3-13 restated. |
| 2026-12-21 | M3-18 done: the editor's account screens driven in a browser against `diagrove-server` with three people and a fourth provider to link (`crates/app/browser-tests/account-live.mjs`, run by `account-live.sh`; 21 checks: sign-in, save, Ctrl+S with If-Match, rename, share with a person, a pending email, role change and removal, view and edit links, link revocation, conflicts between two people and two tabs, tokens that work then stop when revoked, provider linking, export zip, document and account deletion, sign-out). Editor fixes: an arrow key and Ctrl+S in one frame saved the document without the move; a revoked token stayed on screen; linking a provider came back to `/` without the open document; the refusal page told deleted accounts "No account was created"; notices covered window title bars; the conflict message blamed "someone else" for the same person's other tab. |
| 2026-12-21 | Accounts live. Dev switched to public mode (invite only) and prod to open signup on `v0.2.0` (#43: setup leaves unused basic-auth variables when the deploy token cannot delete them); privacy policy and terms at `/legal/privacy/` and `/legal/terms/` in `v0.2.1` (#44); Google app branding filled and published. DP-8, DP-9, DP-10 done. Checked on dev: GitHub and Google sign-in to one account, 24 API checks (documents, sharing, tokens, export, account deletion guard, CSRF, admin); on prod: sign-in, create, read, delete. EV-30's first run against the server: 0 fail, 26 not judged; 08 fourth amendment decides them (dead tokens ignored on public routes; tokens: only an all-documents edit token creates, edit tokens rename, none delete or read grants and links). Added M3-20 to M3-22. |
| 2026-12-21 | 08 seventh amendment (owner's decisions from M3-10): view-link holders read a document's images through `GET /api/links/{link}/images/{hash}`; an image a version refers to joins the document's set only if someone who made the change could already read it; each distinct image counts once against its owner's quota; uploads stay in the set until deletion; the read-back rule excludes repeated element ids, which files may contain and the importer keeps as written. |
| 2026-12-23 | First runs of the built editor against the real server with live editing. EV-31 editor judge against the editor's sync client: 19 of 19. EV-19 and EV-31 ticked (EV-19 last run 2026-12-22: 203 of 209, 0 fail). `crates/app/browser-tests/account-live.sh` (real server, fake providers): one check failed, and it showed that a document just saved to the server stayed on `PUT` instead of going live, so its owner did not see a collaborator's edits; fixed (`Effect::GoLive`, 10-ui "Connection"). The two `PUT` conflict checks in `account-live.mjs` became live checks (saved by acks with no `PUT`, two people seeing each other's edits and presence, two tabs, version history name and restore): 22 of 22 on WebGPU and WebGL2. `edit.mjs` no longer counts the 404s of a file server without account routes: 14 of 14. `account.mjs` 16 of 16, `live.mjs` 10 of 10. EV-32-like flake found and fixed (EV-33): EV-19's control failed three times in CI on the C13 quota-at-seal case; the judge's client took over 45 s in a debug build to make one 60 kB label (20 s here), silent meanwhile, and the stub closed the socket 4408 as 08 says; the case now sends thirty 2 kB labels. |
| 2026-12-22 | M3-10 merged (#9) with the seventh amendment (#10); EV-19 C13 rewritten to it (#8). Protocol judge against the merged server: 203 of 209 pass, 0 fail, 4 not judged, 2 skipped; C1 convergence clean in 6 of 6 repeated sets after four judge-side fixes (a forged update reusing the client's counters, an invalid PUT body, half-open sockets at quiescence, bare-model files). Auth judge 1121 of 1121. Two bugs found by property tests and fixed: the tokenizer refused `<:name>` closed by `</name>`, which roxmltree accepts (#11); the replica could move an edge whose ends are one element directly under the page root, refused by V5, so an honest client was reset (#12; 03 now lists this departure from draw.io). New open items M3-25 and M3-26. |
| 2026-12-20 | DP-8 reworked for D28 (PR #36): one compose stack per environment instead of Coolify databases; the first version's `diagrove-dev-db` and `diagrove-prod-db`, their backups and the restore check removed (R11); the live apps unchanged until the switch. |
| 2026-12-20 | EV-30 judge built: `diagrove-authjudge` drives a server only through the 08 HTTP contract (with its three amendments) using its own fake OIDC and GitHub-like providers; 1119 cases across S1 (43 routes by 20 callers) to S6 (audit rows and secret leaks in responses, audit and log); a reference stub with 56 seeded faults, control clean and all caught. 12-evals "Accounts and permissions" written: how to run it, the server environment it writes, tolerances, what it cannot detect. Not yet run against the server. |
| 2026-12-20 | M3-1, M3-2, M3-6, M3-7, M3-15, M3-16, M3-17 built: `crates/server` (`diagrove-server`, axum) and `crates/store` (Postgres through sqlx, `migrations/0001_accounts.sql`) to the 08 contract, with integration tests against Postgres 17 using a fake OIDC issuer and a fake GitHub. Contract gaps found while building (GitHub endpoint keys, rate-limit keys, 428 error code, version type, title encoding, `/s/` behaviour, token refusals, audit read route) were settled by the 08 amendments (PRs #33 to #35) and built to them: link start as JSON, `/s/` and refusals served by the editor, admin invites, 413 `too_large`, fixed audit action names, and the `/api/test/*` routes for the judge; remaining choices are listed in `crates/server/README.md`. chrono avoided (RUSTSEC-2026-0543); reqwest 0.12 with rustls on ring and native roots, since reqwest 0.13's verifier pulls CDLA-licensed roots. |
| 2026-12-20 | D28: one Docker Compose stack (server, Postgres 17, SeaweedFS, Valkey) for Coolify dev and prod, local and self-hosters; SeaweedFS and Valkey optional by config (08 `DIAGROVE_S3_*`, `DIAGROVE_REDIS_URL`, built in M3-19). DP-8 reworked to compose; the separate Coolify databases removed. Backups deferred by the owner (R11). |
| 2026-12-20 | M3-18, editor side of accounts: `crates/app/src/account` (contract client with no network of its own, state machine, egui windows): sign-in menu from `/auth/providers`, signed-in state from `/api/me`, the refusal page, My documents and Shared with me with quota, open (role decides read-only; new read-only mode in the editor), save with `If-Match` and the 409 choices, save as new, rename, delete, share dialog (grants, pending, links with expiry), view links signed out, tokens page, account page (identities, link a provider, export, deletion with typed email); Ctrl+S follows the document's origin; File > Download a copy. Without a server nothing changes. Unit tests against a Rust stub of the contract; `crates/app/browser-tests/account.mjs` 16 of 16 on WebGPU and WebGL2 against a JS stub (the server branch was not ready). Follows the 08 amendments: link-start answers a URL, the editor page at `/s/{link}` and `/auth/refused`, `?signin=1&return_to=` for edit links, edit links land on `/?doc=<id>`, percent-encoded titles, `too_large`. Unit tests: 28. |
| 2026-12-20 | Accounts decided with the owner (D22 to D27; A4 and A5 replaced): OAuth only through any OIDC provider plus GitHub, done by Diagrove itself; signup open, invite or allow-list per instance (owner's prod open, dev invite only); verified email only; first admin from config; personal spaces with per-document sharing (no workspaces or folders); view links work signed out; pending grants; quotas, rate limits, admin controls; agent tokens now; export and deletion with a 30-day purge; Postgres only. 08 rewritten with the HTTP API contract; 09 Tokens; 12-evals S1 to S6; M3 reordered (M3-8, M3-12 removed; M3-15 to M3-18 added); DP-8 expanded, DP-9 to DP-12 added; risks R9, R10. |
| 2026-12-20 | `v0.1.0` released to https://diagrove.spencerjireh.com (DP-5, DP-6 done). Fixes on the way: the smoke test now reaches the server directly from GitHub (Cloudflare's bot check answered runners with a 403 challenge; #27, #29); a renderer panic on right-to-left labels with spaces, found by the export PR's random test on CI (#30). |
| 2026-12-20 | M2 round 3 merged (#24 SVG and PNG export with editable images, #25 edge creation and editing plus `diagrove interact`, #26 interaction judge). Owner's merge check on the combined tree: parity no regressions, round trip 150/150, edits 286/286, both web builds and determinism pass. First independent interaction score: 145 of 189 (M2-5 set back to in progress). `damaged_clipboard_text_is_handled` failed about once in 200,000 random cases on main: the test, not the decoder, was wrong (a damaged parent can make a second layer, and a cell's parent may then be a pasted layer); fixed. |
| 2026-12-20 | M2-13, engine: `crates/export` (`diagrove-export`) writes PNG and SVG with draw.io's export options (scale, border, transparent or page background, shadow, grid, selection with or without crop, all pages as one SVG with views, DPI), sized as draw.io's export dialog or its command line, and editable images carrying a copy of the diagram as draw.io writes it (`tEXt` or `zTXt` under `mxfile`; SVG `content`). `diagrove_compat_drawio::embed` reads every form draw.io reads, and `import` opens `.drawio.png` and `.drawio.svg`. `diagrove export <in> -o out.png\|out.svg [--page N\|--all] [--scale S] [--border B] [--transparent] [--embed] [--ids a,b]` with draw.io's desktop flag names. Ported from `EditorUi.js`, `Editor.js`, `Graph.js`, `Menus.js` and `export.js` at `9d42d1c`. Checked with `scripts/export-check/check.sh` against the reference container's draw.io 32.8.3 (real, feature and every tenth unit file): 118 of 118 Diagrove images (PNG, SVG, second page, all pages, selection, compressed, scaled with border) open in draw.io as the expected diagram; 114 of 114 editable images written by draw.io's dialogs and its export server open in Diagrove as the source; dialog PNG size equal for 34 of 38 files (the rest are renderer gaps). `diagrove export -t` equals `diagrove render` byte for byte on all 26 real and feature pages. Library builds for wasm32. An `image` fuzz target is added, not yet run. Parity unchanged on all tiers, round trip 150 / 150. The editor's Export menu is not wired. |
| 2026-12-20 | M2-5: edges are drawn and edited in the editor as in draw.io: connection points and hover arrows, drawing from a point or an arrow to a point, the outline, a shape or nothing, and on a selected edge its ends, waypoints (add, move, remove), segments of orthogonal and elbow edges and its label, with draw.io's label keeping. Pointer input became three commands shared by the canvas and the new `diagrove interact`, which replays a script of pointer and key events without a window. 20 scripted drags agree with draw.io. |
| 2026-12-20 | EV-18, interaction half: `diagrove interactions <dir> --editor <command>` judges an editor's `interact` command (a script of pointer and key events at page coordinates, a zoom and the grid) against what real draw.io 32.8.3 saves after the same events. 189 judging cases in `corpus/judge/interact`: move (grid, Shift, Alt, guides, tolerance, zoom), resize from every handle class and aspect-locked shapes, rotate, into and out of containers, edge creation, reconnecting and freeing ends, waypoints and segment handles, edge labels, keys. `scripts/reference/interact-driver.js` sends the events through a headless browser; each expected file is the source plus exactly what draw.io changed and passes draw.io's re-save check. Checks `edit`, `outside`, `drawio` as E6, with a 1e-6 tolerance on computed coordinates and style numbers. Five seeded faulty editors are each caught on every applicable case; a copying editor is clean on 13 of 189. 12-evals: pointer interactions section, E3 gesture level built. |
| 2026-12-30 | Released v0.5.0 to production (agent API, Mermaid, Excalidraw import and export, sketch drawing, fonts). M6-9 merged: shapes without an Excalidraw element are exported as pictures; judge 15690 of 15690. M7-3 merged: install, upgrade and admin guides. M6 complete |
| 2026-12-30 | M6-9 specified: 07 "Contract (M6, fourth round): shapes as images"; a shape with no Excalidraw element is exported as an SVG picture in an image element |
| 2026-12-30 | M6-4 specified: 07 "Contract (M6, third round): export" with the `to-excalidraw` command and a stub; image fallback split off as M6-9; judge M6-10 (X4, X5) |
| 2026-12-30 | M6-4 and M6-10 merged: Excalidraw export (command and editor entry) and its judge; rulings 1 to 17 added to the export contract; judge 14522 of 14522 against the built export on the first run |
| 2026-12-17 | Deployment (DP-1 to DP-4): Docker image, Coolify setup script, tag-based promotion to prod, smoke tests; runbook in `docs/deploy.md`. Decided with the owner: the existing Coolify server, Coolify builds from git, basic auth per environment, `diagrove-dev` and `diagrove` subdomains. EV-29 decided by the owner: Diagrove follows draw.io where `03-document-model.md` differs. |
| 2026-12-17 | EV-29 decided: structural operations follow draw.io. A port of draw.io's model and graph rules (`crates/replica/src/graph.rs`, from `mxGraphModel.js`, `mxGraph.js`, `mxGeometry.js`, `mxUtils.js` and `Graph.js` at `9d42d1c`) runs delete, remove layer, resize, rotate, set terminal, reparent, group, ungroup and fold on a copy of the page, and the replica writes the difference. Edges move to the nearest common ancestor of their ends, parents grow to cover children, freed ends take the end of the drawn route, ungroup keeps drawn groups, fold swaps alternate bounds (now in the model and the exporter) or uses draw.io's preferred size, style keys keep their place or are appended, property edits wrap a cell in `UserObject`, comments in front of a deleted cell stay, the file's page count follows the pages. Edit judge 244 / 286 before, 286 / 286 after (edit 250 / 250, outside 250 / 250, refusals 36 / 36). Two places stay valid where draw.io is not, listed in 03. Parity unchanged on all tiers, round trip 150 / 150. |
| 2026-12-17 | M2-4, part of M2-9, M2-11 and M2-12: the editor edits documents. The open file lives in a replica; move (grid of 10, alignment and equal-distance guides, Alt and Shift as upstream), resize with eight handles, rotate, delete, duplicate, to front and back, group, ungroup, arrow keys, undo and redo, Save as a `.drawio` download with an unsaved-changes marker. Geometry and guides ported from `mxVertexHandler.js`, `mxGraph.js` and `mxGuide.js` and tested against upstream's own output. Edits update the display list in place and redraw only the tiles they touch. Browser checks with real pointer and key events: 12 of 12 on WebGPU and WebGL2, each saved file differs from the original only in the edited cells and renders in real draw.io (24 files). Drag: 60 fps at 100 and 1,000 cells, 57 to 59 fps at 5,000. Editor wasm 20.8 MB raw, 6.8 MB gzipped (+1.4 MB gzip with the replica). |
| 2026-12-16 | M2 pieces without UI. `diagrove apply <in.drawio> --ops <ops.json> -o <out.drawio> [--page N]` applies a JSON array of operations through the replica and exports; a refused operation writes nothing and exits with 2. The JSON form is the plain serde mapping of the operation types (features `serde` and `schema` on `geom`, `model`, `replica`; off in the browser builds), documented with an example per operation in 03 and printed as a JSON Schema by `diagrove ops-schema`; `diagrove info` prints page keys. Tested through the command: every operation on 118 corpus files (4,838 operations), an empty list byte-identical on all 171 files of the unit, feature and real tiers, and random valid sequences re-importing to the replica's document. `crates/library` (M2-6, data half): 39 catalogue entries from upstream's General and UML palettes, search, `diagrove shapes`. `diagrove_compat_drawio::clipboard` (M2-10, format half): draw.io clipboard XML encode and decode with the importer's hardening, a `clipboard` fuzz target (one finding fixed: a cell that is neither vertex nor edge was not copied), and `scripts/clipboard-spot-check.sh`: whole first pages (visible layers) copied, wrapped as a file and rendered by real draw.io are pixel-identical to the source for 15 of 15 real-tier files and 38 of 38 feature and unit files tried (all feature files with a reference render and a 30-file unit sample) (the shared container's HTTP 500s retried); copies of part of a page, nested selections and edges crossing the selection were not checked against draw.io. Not covered: listed in 03, 04 and 10-ui. |
| 2026-12-16 | M2-1, M2-3: editable document model. DM1 closed with Loro after a measured comparison with Yrs and Automerge (`spikes/crdt`); DM2 to DM4 closed. New crate `crates/replica`: CRDT storage, 25 typed operations through one entry point, change events, per-user undo with groups, snapshots and updates, schema version with a migration hook. `crates/model` keeps its read API and gains tree queries and order keys. Loro adds about 1.1 MB gzip to the WASM bundle (AR3). |
| 2026-12-16 | EV-18, edit half: `diagrove edits <dir> --editor <command>` judges an editor against real draw.io's result for the same script of operations. 286 judging cases in `corpus/judge/edits` (250 results, 36 refusals) covering every operation; expected files are built from draw.io's own saves by `scripts/reference/edit.sh` (headless browser, draw.io's model API) and verified by draw.io reading them back. Checks reported separately: edit made as draw.io makes it, nothing outside the edit changed, same pixels in draw.io, nothing written on refusal. Six seeded faulty editors and a control as a permanent test; scorecard row, "not measurable yet" without an editor. 12-evals: E6 as built, gesture-level E3 and E4 specified to be built next. EV-27 to EV-29 opened. |
| 2026-12-16 | EV-18, round-trip half: `diagrove roundtrip <dir> --converter <command>` checks semantic XML equality, render equality through real draw.io (`--drawio`), Diagrove render equality and idempotence, each reported on its own, with a row in the scorecard. 150 judging files with 199 reference pages in `corpus/judge/roundtrip`; 38 seeded losses and 8 tolerated rewrites as a permanent test. The equivalence is defined in 12-evals. Edited-document round trip and interaction tests are specified, not built. |
| 2026-12-16 | Editor shell (`crates/app`, `scripts/build-app.sh`): AR1/UI1 decided (egui/eframe on wgpu, WebGPU with WebGL2 fallback) after spikes of egui and iced; canvas decided as CPU tiles from `render` composited on the GPU, so the canvas equals `diagrove render` (RT5: 18 of 18 `corpus/real` pages pass the strict diff at 100% on both backends, 17 with no differing pixel). 60 fps pan and zoom at 100, 1,000 and 5,000 cells in headless Chromium on an Apple M6, soft during a zoom, frames up to 125 ms while sharpening at 5,000 cells. M1-28 and M2-2 done, M2-4 read-only half. Editor wasm 15.5 MB raw, 5.4 MB gzipped. Firefox and Safari not tested; no accessibility tree on the web (RT4 finding in 05). |
| 2026-12-16 | M2-12, export half: `diagrove_compat_drawio::export` and `diagrove convert`. Import now keeps the source text of everything it reads in the passthrough bags and export writes it back, patching only what the model changed (decision DC5 in 04-drawio-compat). With the default options all 767 corpus files (unit 148, feature 8, real 15, judge 296, external 300) convert byte-identically; with every page-encoding and layout option they are semantically equal and the export is a fixed point. 135 exported files (45 sources, three option sets, 144 pages) render pixel-identically in draw.io. Renderer output is unchanged. An empty `<diagram>` now imports as an empty page with a warning. A `roundtrip` fuzz target is added. Judging by `corpus/judge/roundtrip` is separate. |
| 2026-12-15 | M1-23 to M1-25: HTML labels are laid out and painted without a browser. `crates/text` gains a tolerant HTML fragment parser, inline CSS, inline and block layout with margin collapsing, lists, automatic table layout (separated and collapsed borders, spans) and image placeholders, matched to Chromium measurements; `crates/scene/src/label.rs` ports draw.io's HTML label placement. Upright glyphs are hinted and pixel-snapped as Chromium draws them. Not matched: Tlwg Typo for generic monospace (not bundled), dashed and dotted border phase, glyph clipping, group opacity; see 05-rendering-and-text. The tag and property counts across the corpus are in the same spec. |
| 2026-12-15 | Evals: `docs/specs/12-evals.md` (verification plan by stage; rules EV1 to EV4, carrying D18 and D19). Strict graded diff replaces the tolerant one as the meaning of pass: unit 129 / 148 (was 148), feature 0 / 8 (was 4), real 0 / 18 (was 1). Failing pages are listed in `eval/known-failures.tsv` and CI holds each tier to that list. Seeded-defect suite (`eval/seeded`, 24 defects, 23 caught, tolerant diff caught 2), `diagrove scorecard` with feature coverage and `eval/history.tsv`, a gallery per tier, and fixtures for later stages in `eval/fixtures`. EV-1 to EV-5 and EV-15, M1-26 and M1-34 done. |
| 2026-12-15 | Independent judging and measurement. `corpus/judge` (296 files, 299 pages: HTML labels, shapes, edges) is written by a session that did not build those features; 145 / 299 pages pass on the default thresholds. External tier grown from 15 to 300 files from 199 repositories (381 pages; draw.io renders 364; 34 / 364 pass). `diagrove census` counts features in a directory and `eval/census.tsv` holds the external tier's census. `diagrove gate` renders every page in its own process with a time limit: over the external tier 0 panics, 0 crashes, 0 timeouts, 1 error (an empty page). CI runs the gate on the unit, feature and real tiers. |
| 2026-12-15 | Robustness and baselines (M1-31, M0-14): `crates/robust` and `fuzz/` (five cargo-fuzz targets, property and resource-limit tests), a hash manifest of `corpus/unit` output checked in CI natively and for WebAssembly (identical on macOS arm64, Linux arm64, emulated Linux x86-64 and WASM), `scripts/bench.sh` with a baseline in `eval/perf/` (no budgets set), and `eval/features.tsv` from the pinned upstream source (112 shapes, 315 style keys, 9 edge styles, 17 perimeters, 22 markers). Four crashes found and fixed: a size clamp in `shapes`, extreme coordinates and stroke widths in `render`, an empty hint list in the segment router. |
| 2026-12-15 | Eval track (EV) added. Decisions D17 to D21: readiness judged per stage by a verification plan, builder and judge separated, coverage counted only on passing files, thresholds set after a baseline, numbers gate with a gallery for review. Merged pull requests are verified by a scorecard rerun on the combined branch. External corpus tier added (15 files, fetched on demand). |
| 2026-12-14 | M1-29: `crates/web` (`diagrove-web`, wasm-bindgen) and a static viewer page in `web/`, built by `scripts/build-web.sh`. The page shows the CPU render as PNG or SVG; it is a stopgap, not the Rust-drawn UI of 10-ui. |
| 2026-12-14 | Real corpus tier (`corpus/real`, 15 authored diagrams, 18 pages) and a gitignored private tier (`corpus/private`). Parity measures every page of a file; references for later pages are `X.pN.ref.png`. The report and `summary.json` name each page and rank the renderer's known gaps. CI runs the real tier as report-only. |
| 2026-12-14 | Edge routing ported from `mxEdgeStyle.js` and `mxGraphView.js` (M1-19, part of M1-20): all edge styles there plus isometric, terminal point logic, rounded edge corners. 87 unit corpus files added. |
| 2026-12-14 | M1-32: text shaping moved from `rustybuzz` to `harfrust`, font metrics and outlines to `skrifa`. Renders of `corpus/unit` and `corpus/feature` are byte-identical before and after. The RUSTSEC-2026-0206 ignore is gone from `deny.toml`. |
| 2026-12-14 | First implementation pass: workspace of 11 crates, `.drawio` import, basic shapes, straight edges, arrowheads, plain labels, PNG and SVG output, parity harness with draw.io reference renders. L1 closed. Text uses `rustybuzz` with glyph outlines instead of `cosmic-text`. Liberation 2.1.5 (OFL) bundled; the 1.x series is GPL and excluded. |
| 2026-12-14 | Project created. Decisions D1 to D16 and assumptions A1 to A9 recorded. draw.io licence checked at commit `9d42d1c`; D16 added because stencils carry separate terms. |
