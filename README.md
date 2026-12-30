# Diagrove

Diagrove is a self-hosted diagram editor written in Rust that runs in the browser
through WebAssembly. It reads and writes the `.drawio` file format and aims to render
diagrams the way draw.io does, close to pixel for pixel, while running as a single
server you host yourself.

Diagrove is an independent project. It is not affiliated with, endorsed by, or
sponsored by draw.io Ltd or draw.io AG. "draw.io" is a trademark of its owners.

![The Diagrove editor showing a swimlane purchase-approval flowchart](docs/images/editor-swimlane.png)

<table><tr>
<td><img src="docs/images/editor-uml.png" alt="A UML class diagram open in Diagrove"></td>
<td><img src="docs/images/editor-erd.png" alt="An entity-relationship diagram open in Diagrove"></td>
</tr></table>

The screenshots show sample diagrams bundled with Diagrove; open them on any instance
with `/?file=samples/<name>.drawio`.

## Status

Diagrove is early and under active development. What works today:

- **Rendering:** `.drawio` files with the common shapes, orthogonal and other edge
  styles, arrowheads, HTML labels and multiple pages, measured continuously against
  draw.io's own output (see [Parity](#parity)).
- **Lossless round trip:** a file opened and saved keeps everything in it, including
  what Diagrove does not interpret yet.
- **Editor:** select, move, resize, rotate, snap, draw and edit edges, group, undo
  and redo, copy and paste, export to PNG and SVG, keyboard shortcuts that follow
  draw.io's defaults.
- **Server:** sign-in with GitHub or any OpenID Connect provider, documents saved
  on the server with version checks, sharing with people and by link, agent tokens,
  account export and deletion, per-user quotas and rate limits.

In progress: real-time co-editing (the protocol is specified in
[08](docs/specs/08-collaboration-and-server.md)), presence, version history, and the
remaining draw.io shapes and styles. Planned: live Mermaid blocks, Excalidraw import,
and an HTTP and MCP API for AI agents. [TRACKER.md](TRACKER.md) has the detail.

## Running a server

The quickest way to run Diagrove is the Docker Compose stack: the server, Postgres,
and optionally SeaweedFS (S3 storage for images) and Valkey (shared rate-limit
counters).

```bash
cp .env.example .env
```

Fill in at least `POSTGRES_PASSWORD`, `DIAGROVE_SESSION_SECRET`, the SeaweedFS and
Valkey passwords and one sign-in provider in `.env` (the file explains each key;
[docs/install.md](docs/install.md) walks through it, including an install without
SeaweedFS and Valkey), then:

```bash
docker compose up -d
```

The editor is then served on <http://localhost:8080>. Without signing in, the editor
opens and saves `.drawio` files on your own computer; signing in adds saving to the
server and sharing.

The guides for people who host Diagrove:

| Guide | Covers |
|---|---|
| [docs/install.md](docs/install.md) | Requirements, quick start, every setting, GitHub and OpenID Connect sign-in, naming the admin, signup modes, reverse proxy and TLS, image storage, health endpoints |
| [docs/upgrade.md](docs/upgrade.md) | Versions and tags, upgrading, what to check afterwards, rollback, backups and restore |
| [docs/admin.md](docs/admin.md) | Accounts, invites, blocked domains, quotas, rate limits, sharing and public links, agent tokens and MCP, the audit log, logs, troubleshooting |
| [docs/deploy.md](docs/deploy.md) | The maintainer's own deployment on Coolify and the release promotion workflow |

The stack does not back anything up. [docs/upgrade.md](docs/upgrade.md#backups)
describes the manual procedure to use until backups are built in.

## Building from source

Diagrove needs Rust 1.85 or later. The browser builds also need the
`wasm32-unknown-unknown` target; the scripts install the matching `wasm-bindgen` CLI
into `target/web-tools/` if it is not on the `PATH`.

```bash
rustup target add wasm32-unknown-unknown
```

The editor, built and served on <http://localhost:8018>:

```bash
scripts/build-app.sh --serve
```

`?renderer=webgl2` forces the WebGL2 path; `?file=samples/<name>.drawio` opens one of
the `corpus/real` diagrams.

A read-only viewer with the same renderer, served on <http://localhost:8017>:

```bash
scripts/build-web.sh --serve
```

The command-line tool renders, inspects and converts files:

```bash
cargo run --release -p diagrove-cli -- render corpus/unit/structure-flowchart.drawio -o out.png
```

```bash
cargo run --release -p diagrove-cli -- info corpus/feature/swimlane.drawio
```

```bash
cargo run --release -p diagrove-cli -- convert corpus/real/org-chart-company.drawio -o out.drawio
```

`info` lists what in a file was not rendered faithfully. `convert` reads a file and
writes it back unchanged in meaning; `--pages plain|compressed` and
`--layout pretty|compact` change only the page encoding and whitespace.

## Parity

Rendering is measured against references made by real draw.io:

```bash
cargo run --release -p diagrove-cli -- parity corpus/unit
```

This compares every page with its committed reference using the strict diff of
[12-evals](docs/specs/12-evals.md) and writes `parity-out/report.html` and a
side-by-side gallery. `corpus/real` holds realistic full diagrams and gives the
headline number; `corpus/external` is a larger set of diagrams from other open-source
projects, downloaded on demand by `scripts/fetch-external-corpus.sh` and never
committed; `corpus/private` is a gitignored place for your own files. Pages that do not
pass yet are listed in `eval/known-failures.tsv`.

```bash
cargo run --release -p diagrove-cli -- scorecard
```

The scorecard runs every tier present and writes `parity-out/scorecard.html`.
Regenerating references needs Docker:

```bash
scripts/reference/render.sh --force corpus
```

## Repository layout

| Path | Contents |
|---|---|
| `crates/` | The Rust workspace: model, `.drawio` compatibility, styles, shapes, routing, text, rendering, export, the editor (`app`), viewer (`web`), server, storage, CLI, and the evaluation crates |
| `docs/specs/` | The specifications the code is built against |
| `docs/install.md`, `docs/upgrade.md`, `docs/admin.md` | Guides for people who host Diagrove |
| `docs/deploy.md` | The maintainer's Coolify deployment and release workflow |
| `corpus/` | Test diagrams with reference renders, all written for this project |
| `eval/` | Evaluation data: feature inventory, census, known failures, fixtures |
| `deploy/` | Compose overlays, the Coolify setup script, the smoke test |
| `scripts/` | Build, reference-rendering and check scripts |

## Specifications

| Spec | Covers |
|---|---|
| [00-overview](docs/specs/00-overview.md) | Goals, non-goals, decisions, glossary |
| [01-licensing](docs/specs/01-licensing.md) | What may be reused from draw.io and how |
| [02-architecture](docs/specs/02-architecture.md) | Crates, runtime layout, data flow |
| [03-document-model](docs/specs/03-document-model.md) | Native model and CRDT mapping |
| [04-drawio-compat](docs/specs/04-drawio-compat.md) | `.drawio` import, export, lossless round trip |
| [05-rendering-and-text](docs/specs/05-rendering-and-text.md) | Renderer, shapes, edge routing, rich text |
| [06-mermaid](docs/specs/06-mermaid.md) | Mermaid support |
| [07-excalidraw](docs/specs/07-excalidraw.md) | Excalidraw import and export |
| [08-collaboration-and-server](docs/specs/08-collaboration-and-server.md) | Server, accounts, sharing, sync |
| [09-agent-api](docs/specs/09-agent-api.md) | Agent tokens, HTTP API and MCP server |
| [10-ui](docs/specs/10-ui.md) | Editor interface |
| [11-testing-and-parity](docs/specs/11-testing-and-parity.md) | Parity corpus, reference environment, CI gates |
| [12-evals](docs/specs/12-evals.md) | Verification plan, strict diff, independent judges |

## Contributing and security

See [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately as
described in [SECURITY.md](SECURITY.md), not in public issues.

## Licence

Apache License 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). Parts of the code
are ported from draw.io, which is also Apache-2.0; each ported file says so in its
header and [01-licensing](docs/specs/01-licensing.md) keeps the full list.

The bundled fonts in `assets/fonts/` are under the SIL Open Font License 1.1, except
Comic Shanns, which is MIT; each folder has its licence text. draw.io's stencil
libraries, icons and templates are not part of this repository and are not covered by
its licence.
