# 00 Overview

Status: accepted (2026-12-14)

## Goal

An open-source, self-hosted, real-time collaborative diagram editor, written in Rust and
running in the browser via WebAssembly, that:

1. Opens and saves `.drawio` files at near pixel-identical fidelity with a lossless round trip.
2. Hosts Mermaid diagrams as live, code-backed blocks on the same canvas.
3. Imports Excalidraw scenes as native hand-drawn-style shapes.
4. Lets AI agents read and edit diagrams through an API and MCP server.

It is a new editor. It does not embed or fork the draw.io application.

## Non-goals

- Native desktop or mobile apps.
- Offline editing (first versions require a server connection).
- A built-in AI chat panel.
- Rendering HTML labels or Mermaid by delegating to the browser DOM, mermaid.js or a
  headless browser.
- Other text diagram formats (D2, PlantUML, Graphviz) for now.
- Cloud drive integrations (Google Drive, OneDrive and so on).
- SSO.

## Decisions

Each decision has an ID used by the tracker and the other specs.

| ID | Decision | Choice |
|---|---|---|
| D1 | Editor core | New editor from scratch |
| D2 | Language | Rust throughout, including rendering and UI |
| D3 | Platform | Browser only, via WASM, self-hosted server |
| D4 | Users | Multi-user, real-time co-editing |
| D5 | Native format | Own CRDT-friendly model; other formats are import/export |
| D6 | draw.io fidelity | Near pixel-identical, including stencils, edge routing, HTML labels |
| D7 | draw.io round trip | Lossless for everything draw.io understands |
| D8 | draw.io reuse | Stencil XML loaded as data; routing and shape code ported to Rust |
| D9 | HTML labels, Mermaid | Reimplemented in Rust |
| D10 | Mermaid on canvas | Live code-backed blocks, with detach-to-shapes |
| D11 | Excalidraw on canvas | Converted to native shapes in a sketch style |
| D12 | First milestone | Read-only `.drawio` viewer verified by image diff |
| D13 | AI | HTTP API and MCP server; agents are collaborators |
| D14 | Licence | Apache-2.0 |
| D15 | UI | draw.io's general layout and shortcuts, own visual design |
| D16 | Stencil distribution | Never committed here; fetched separately (see 01-licensing) |
| D17 | Readiness | Judged per stage (viewer, editor, collaboration, agent API, Mermaid) by one eval spec written as a verification plan (12-evals); only the current stage's evals are implemented |
| D18 | Builder and judge | A session that builds a feature does not author the files that judge it; judging files live in `corpus/judge` |
| D19 | Coverage rule | A feature counts as covered only when a file isolating it passes the strict diff and a real or external page using it passes |
| D20 | Thresholds | Readiness and performance thresholds are set by the owner from a measured baseline, not chosen in advance |
| D21 | Verdict | Automated numbers decide pass or fail; a side-by-side gallery is generated for human review |
| D22 | Identity | Diagrove signs people in itself, OAuth only: any OpenID Connect provider plus GitHub, chosen per instance in config. No local passwords, no email sign-in links, no outgoing mail (08, "Identity") |
| D23 | Signup | Per instance: open, invite only, or an allow-list of emails and domains; only provider accounts with a verified email; first admin named by email in config (08, "Signup") |
| D24 | Structure and sharing | A personal space per user plus sharing per document: roles owner, editor, commenter (later), viewer; view and edit links; view links work signed out; pending grants for emails without an account. No workspaces or folders (08, "Roles and sharing") |
| D25 | Storage | Postgres from the start, one database per environment; images on a volume, content-addressed (08, "Storage") |
| D26 | Agent tokens | Built with accounts: scoped read or edit, all or chosen documents, revocable, every use attributed; the agent HTTP API and MCP endpoint follow in M4 (09, "Tokens") |
| D27 | Leaving | Self-serve export of all documents as `.drawio` and account deletion; owned documents are deleted 30 days later (08, "Account export and deletion") |
| D28 | Deployment stack | One `docker-compose.yml` in the repository runs Diagrove everywhere (the owner's Coolify dev and prod, local, self-hosters): the server, Postgres 17, SeaweedFS (S3 storage for images) and Valkey (rate-limit counters). Only the server and Postgres are required; images fall back to a disk folder and rate limits to memory when the others are not configured. Backups deferred by the owner (accepted risk R11). Decided 2026-12-20 |

## Assumptions

Defaults chosen without an explicit decision. Each can be overturned; record the change
in TRACKER.md.

| ID | Assumption |
|---|---|
| A1 | Mermaid port order: flowchart, sequence, then class, state, ER; others later |
| A2 | Collaboration uses an existing Rust CRDT library, not a custom one |
| A3 | No offline editing |
| A4 | Replaced 2026-12-20 by D22 to D24 (was: local accounts, per-document owner/editor/viewer roles, share links) |
| A5 | Replaced 2026-12-20 by D25 (was: SQLite by default, Postgres optional); version history still planned |
| A6 | GPU rendering through wgpu: WebGPU with a WebGL2 fallback |
| A7 | Parity pass: under 1 percent differing pixels per page, after anti-aliasing tolerance |
| A8 | Excalidraw: import plus best-effort export |
| A9 | Mermaid export from native shapes keeps structure only |
| A10 | Sync runs on a single server node (CS3); a per-document Postgres lock guards against a second writer. Several nodes would need routing by document and a Valkey fan-out (08, "Several server instances"). Assumed 2026-12-21 |
| A11 | After a lost connection the editor stays editable for 10 s, then read-only until it reconnects; unsent changes are kept in memory only (08, "Reconnect and the read-only grace period"). Assumed 2026-12-21 |
| A12 | Version history retention: latest, created, restored and named versions kept for the life of the document; others all for 24 hours, hourly for 7 days, daily for 90 days, weekly after; every stored version counts against the byte quota, and a document keeps at most `DIAGROVE_HISTORY_VERSIONS` versions (default 100) (08, "Retention" and "Limits"). Assumed 2026-12-21; quota and cap amended 2026-12-21 by DP-12 F1 |
| A13 | Version history is visible to editors and owners only; viewers and commenters see the current content (08, "Version history", "Who"). Assumed 2026-12-21 |
| A14 | Sync limits: 50 sockets per document, 20 per user, 4 MiB per update frame, 30 updates per second per socket, 50,000 elements and 64 MiB of CRDT state per document (08, "Limits (M3-11, A14)"). Assumed 2026-12-21 |
| A15 | An update the server refuses resets the sending editor: its replica is reloaded from the server and its unsent changes made after the refused one are discarded, with a notice; they are not replayed (08, "Updates, acks and nacks"). Assumed 2026-12-21 |
| A16 | Automatic versions are sealed on an HTTP read after live edits, 10 minutes after the first unsealed edit, when the last person leaves, and at server shutdown (08, "What a version is"). Assumed 2026-12-21 |
| A17 | Signed-out view-link readers see live edits and others' presence but are not shown to anyone (08, "Presence"). Assumed 2026-12-21 |

## Glossary

- **Cell**: draw.io's unit of content (`mxCell`): a vertex, an edge or a group.
- **Style string**: draw.io's `key=value;key=value` per-cell styling.
- **Stencil**: an XML shape definition in draw.io's stencil libraries.
- **Passthrough**: draw.io data the editor does not interpret but preserves for export.
- **Live block**: a canvas element whose geometry is generated from source text.
- **Parity corpus**: the set of `.drawio` files with reference renders used to measure fidelity.
