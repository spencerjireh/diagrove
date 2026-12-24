# diagrove-agentjudge

The black-box judge for the agent API: rows A2 and A3 of `docs/specs/12-evals.md`
("Agent API"), groups G1 to G8. It drives a running server over HTTP, the sync
WebSocket and `POST /mcp` only, and judges what comes back against
`docs/specs/09-agent-api.md` ("Agent API contract (M4)") and the rules of
`docs/specs/08-collaboration-and-server.md` that section uses unchanged. Every case
names the sentence it checks (`run --list-cases` prints them).

It was written from 09, 08, 03 and 12-evals alone (decision D18). It does not read
`crates/server`, `crates/store`, `crates/layout` or the MCP surface. It uses
`diagrove-authjudge` for sign-ins through the fake identity provider, tokens, the test
clock and the audit route; `diagrove-syncjudge` for its socket client and helpers;
`diagrove-replica` (public API), `diagrove-model` and `diagrove-compat-drawio` to write
and read documents. Its fixtures are written in `src/judge/fixtures.rs`; no file comes
from anywhere else (licensing rule R4).

## Running it against a server

The integrator runs this. The judge's author never has: the suite has only met its own
reference stub.

```bash
cargo build --release -p diagrove-agentjudge -p diagrove-server
target/release/diagrove-agentjudge env --public-url http://127.0.0.1:8090 --out judge.env
# add DIAGROVE_DATABASE_URL (an empty database), DIAGROVE_DATA_DIR, DIAGROVE_STATIC_DIR
# and DIAGROVE_SESSION_SECRET to judge.env, then start the server with it:
set -a; . ./judge.env; set +a
target/release/diagrove-server > server.log 2>&1 &
target/release/diagrove-agentjudge run --env judge.env
```

Port 8080 is not the default here; any loopback port works, and the URL given to `env`
must be the server's `DIAGROVE_PUBLIC_URL`.

### What it needs from the server

- A loopback address, and the environment `env` writes: the auth judge's settings
  (the fake OpenID Connect and GitHub providers on ports 9111 and 9112 with secrets
  generated at that moment, the two admin emails, `DIAGROVE_TEST_CLOCK=1`), with
  `DIAGROVE_RATE_SAVE=120/60`, `DIAGROVE_RATE_CREATE=60/60`,
  `DIAGROVE_RATE_TOKEN=600/60`, `DIAGROVE_RATE_SYNC=120/60` and
  `DIAGROVE_QUOTA_DOCUMENTS=50`. `run --env` refuses a file without these. Every case
  signs in its own people, so the per-user buckets are reached only by the case about
  them (G8, the save rate: 121 batches by one user).
- The test-only routes of 08: `GET` and `POST /api/test/clock` (the fake providers take
  their time from it, and the expired-token case advances it by 601 s),
  `GET /api/test/audit?after=` (G6) and `GET /api/test/documents/{id}/storage` (its
  `version` and `unsealed`: G3, G4 and G6 judge "does not seal" with it).
- The routes of 08 the cases set up with: sign-in through the provider,
  `POST /api/documents` with `X-Diagrove-Title`, grants (create and delete), tokens
  (create with `scope`, `documents`, `expires_at`; delete), versions,
  `GET /api/documents/{id}` and `/meta`, `POST /api/admin/users/{id}/disable`, and the
  sync socket.
- An empty database is best: the run signs in a few hundred users, creates a few
  hundred documents and leaves them.

Options of `run`:

| Option | Default | |
|---|---|---|
| `--only <text>` | all | cases whose name contains the text, or whose group (`G1`..`G8`) or area is the text |
| `--fast` | off | leaves out the one real-time case (an agent's presence ends 30 s after its last batch; about 45 s) |
| `--rate-attempts <n>` | 400 | batches the rate case sends before it gives up on a 429; 0 skips it |
| `--out <dir>` | `parity-out/agent` | `summary.json`, `table.txt`, `report.html` |
| `--list-cases` | | the cases with the sentences they cite |

Standard output ends with `N of M cases pass; F fail; U not judged`, a line per group
with its count of checks, and the failures. The exit status is 1 when any case fails.
A full run against the stub takes about a minute.

## The checks, per group

119 cases. Each case makes several assertions; the count is of cases.

| Group | Cases | What they check |
|---|---|---|
| G1 Pages and elements | 11 | `pages` (key, name, index, element count, bounds, null for an empty page); `@N` from 1 and 404 for an unknown page; every field of `<element>`; kinds; `geometry` as stored against `bounds` on the page for a nested child and a relative child; edges and free ends; `text` for HTML labels; flags and properties; paint order; the `ids` filter and its 404; `X-Diagrove-State` equal across routes and callers and changing with the document |
| G2 Outline | 12 | whole outlines compared byte for byte: the contract's example (with consistent numbers), the kind rule, quoting and escaping, the 200-character cut, `hidden` and `collapsed`, unconnected ends and `(?)`, a label cell under its edge, quoted ids, order and indentation, rounding and negative positions, the empty page, content type and line ends |
| G3 Image and export | 12 | PNG by default and its size; `scale` and its range; `ids`; `region`; both together; the 16,000,000 pixel cap; the 1 by 1 transparent picture; SVG and unknown formats; the picture changes when the document changes; `.drawio` export of the live document with `Content-Disposition`; SVG and PNG export with `page` defaulting to `@1`; no read seals a version. Pixels are not compared with any renderer |
| G4 Batch | 39 | each of the 25 operations of 03's JSON form read back through `elements`, `pages` and the outline (12 cases); `@N` in `page`; atomicity; ids created and reused in one batch, kept when free, generated for null; `created`, `changed` and `state`; `if_state`; each of the 18 refusal codes with its `op` index at two positions (18 cases); malformed bodies as 400 without `op`; the 500-operation cap; a label over 1 MiB; sealed text over 10 MB; a session's batch |
| G5 Layout | 12 | over a graph without cycles, one with a cycle, a forest and a nested page: no overlap, spacing by `node` and `rank` (defaults, custom, 0 and 1000), every non-cycle edge pointing in each of the four directions, sizes, labels and styles kept, the top-left kept, waypoints cleared, `tree` centring and its `layout` refusal, `grid` rows of `ceil(sqrt(n))` in the order given, `ids` null and named, children moving with containers, hidden layers untouched, `mixed_parents`, determinism, a layout in the batch that created its shapes |
| G6 Live effects | 10 | a batch reaches a socket as one update and the socket's replica converges with the routes; the routes read a socket's unsealed edits; a socket opened later receives the batch; the agent `join` (kind, token, user, colour), once, and in a later `welcome`; `selection` equal to `changed` and nothing else; no early `leave`; `leave` 30 s after the last batch; a session is not listed; a batch does not seal and the version sealed later lists the token in `authors`; the audit row (actor, number of operations, no content) |
| G7 MCP | 10 | `initialize` (revision, tools only, no session id); statelessness; the eight tools with descriptions and argument schemas; each tool compared with its route (documents, pages, outline with its `state` line, elements, image blocks, batch, export); refusals as `isError` with the route's JSON body; bearer-only authentication with the `WWW-Authenticate` challenge |
| G8 Permissions | 13 | every read route and the batch as owner, editor, viewer, commenter, stranger and signed out; CSRF and `Origin` for sessions; `edit` and `read` tokens of an owner, an editor, a viewer and a stranger; tokens limited to listed documents; revoked, expired and unknown tokens; a disabled user's token; the MCP tools for each kind of token; the save rate per user; a document that is read-only for its size |

## The reference stub and seeded faults

A reference stub inside the crate (`src/stub`: in memory, written from the contracts
for this purpose only, with its own small layout and a renderer that draws coloured
boxes) passes every case. Each of 90 seeded faults bends one rule and must fail at
least one case of the group it is seeded for:

```bash
target/release/diagrove-agentjudge run --stub                   # the control
target/release/diagrove-agentjudge run --stub --fault non-atomic
target/release/diagrove-agentjudge run --list-faults
target/release/diagrove-agentjudge run --seeded-faults --jobs 6   # control and every fault
```

`--seeded-faults` writes `detection.txt`, `.json` and `.html` and the control's reports
under `control/`; it reports a case the control fails as over-strict and a fault no
case catches as missed. `cargo test -p diagrove-agentjudge` does the same: the control
on every case, the real-time one included, and each fault on the cases of its group.

Faults per group: G1 9, G2 9, G3 11, G4 13, G5 12, G6 12, G7 11, G8 13.

## What is not proven, or not judged

- The stub draws boxes, not diagrams, and G3 judges sizes, types, limits and that the
  picture changes with the document. That the image is "the page as the viewer draws
  it" is not judged here: 12-evals leaves rendering to the renderer's own evals.
- G5 checks the invariants the contract states. It does not judge how good a layout
  looks, how edges are routed afterwards, or `grid` and `tree` in directions other than
  those the cases name (`grid`: down; `tree`: down and right).
- "One undo step" (09 "Batch") cannot be seen from outside the server; G6 checks the
  nearest observable thing, one update per batch.
- `bounds` of edges and of label cells on edges depend on routing: G1 checks an edge's
  box only loosely, and G2 the label cell's line only up to its position. The page size
  in the outline's first line is checked on pages whose hidden parts and free edge ends
  lie inside the box of their visible shapes, so the cases do not depend on whether
  those count.
- Quota (`quota_exceeded`) on a batch, and a document made read-only by its owner's
  byte quota, are not exercised: reaching the quota needs settings the shared judge
  environment does not carry. Read-only for size is.
- The rate case judges the user's save bucket. The token's own bucket
  (`DIAGROVE_RATE_TOKEN`) is set high and not reached.
- MCP `GET` and `DELETE` on `/mcp` are judged only for authentication.
- The points where the contract is silent or at odds with itself are listed in the
  pull request that added this crate ("Contract questions"); each case there follows
  the reading closest to the text and accepts both where the text allows two.
