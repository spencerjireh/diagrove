# 09 Agent API

Status: contract for M4 (2026-12-24)

Covers D13.

## Principle

An agent is a collaborator. Its edits go through the same model operations, permission
checks and sync path as a person's, appear live to everyone in the document, show up in
presence as an agent, and are undoable as that agent's changes.

There is no model provider integration in the server and no chat panel in the editor.

## Surfaces

1. **HTTP API**: REST-style, JSON, token auth. The source of truth.
2. **MCP server**: the same operations exposed as MCP tools over streamable HTTP, served
   by the main binary.

## Operations

Documents:
- list, create, get metadata, rename, delete, list versions, create named version
- import (`.drawio`, Excalidraw, Mermaid source), export (`.drawio`, SVG, PNG, PDF later)

Reading a page, in forms suited to a model:
- **Outline**: elements as a compact tree with id, kind, label text, parent, connections.
- **Full**: every element with geometry and style.
- **Image**: PNG render of a page or region, so an agent can check its own work.

Editing:
- add, update, delete elements; connect two elements; move, resize, reparent, reorder
- set label text; set style properties
- insert or update a live Mermaid block from source
- auto-layout a selection (layered, tree, grid)
- **Batch**: several operations applied atomically as one undo step

Addressing: elements by ID. Creation calls accept caller-chosen temporary IDs so a batch
can connect elements it has just created.

## Tokens

Built with accounts (D26), before the rest of this API, so the permission model has
tokens from the start.

- Created by a signed-in user on the tokens page (`POST /api/tokens`, 08 "HTTP API
  contract"). A token is `dgv_` followed by 32 random bytes in base64url; it is shown
  once and stored only as its SHA-256 hash with the last four characters for display.
- Scope: `read` (read documents) or `edit` (also create, save and rename); `documents` is either
  all documents the user can reach or a list of ids. Only an `edit` token for all
  documents may create one; no token may delete a document or read its grants or links
  (08, fourth amendment). A token never does more than its
  user could: a token for a document the user only views cannot save it. A token can
  never manage grants, links, other tokens, the account or admin settings.
- Optional expiry; revocable at any time; all of a user's tokens stop when the user is
  disabled or deleted.
- Sent as `Authorization: Bearer <token>`; exempt from the browser CSRF header.
- Every write made with a token is recorded as made by the token's user, marked as
  agent-made with the token's id, in the document's version history and the audit log.
- Token use is rate limited per token, separately from the user's browser limits.

## Safeguards

- Tokens are scoped (read, edit; all documents or specific ones) and revocable.
- Every write is attributed to the token's owner and marked as agent-made in history.
- A batch that would violate a model invariant is rejected whole, with the reason.
- Size limits per request and rate limits per token.

## Agent API contract (M4)

The builder of the server, the builder of the MCP surface and the independent judge
(12-evals, "Agent API") all work from this section. It adds routes to the HTTP API
contract of 08 and uses its rules unchanged: error format and codes, authentication
(session cookie or `Authorization: Bearer <token>`), CSRF for sessions, "Not found and
not allowed", rate limits, and sealing. Every route here is open to a session and to a
token; a token needs the document in its `documents` and, for writes, scope `edit`.

Decisions taken here: no "propose" mode in M4 (AG1: an agent's edits land like a
person's and are undone through history); auto-layout is Diagrove's own code in a new
crate `layout`, with no third-party layout engine, shared with Mermaid later (AG2);
the outline is format `outline 1` below, evaluated with real agents in M4-8 and free to
change to `outline 2` after it (AG3).

### Live state

The agent routes read and write the **live document**: the state a sync socket would
receive now, unsealed edits included. They do not seal a version. A write is applied
as one update from a server-held peer for that request, validated like any update
(08 V1 to V7), stored before the response (08, "Durable before acknowledged") and
broadcast to every socket on the document. A document with no socket open is loaded,
changed and left to seal as any live edit does (08, "Version history": `auto`). The
sealed version that results lists the token's user in `authors` with the token (08,
"Version history").

### Pages

`{page}` in a path is a page key, or `@N` for the Nth page counting from 1.

| Method and path | Who | Result |
|---|---|---|
| `GET /api/documents/{id}/pages` | viewer and up | 200 `[{"key","name","index","elements","bounds":{"x","y","width","height"}\|null}]` in page order; `index` counts from 0; `elements` counts shapes and edges; `bounds` is the union of the `bounds` of the page's visible shapes and edges, null when there is none |
| `GET /api/documents/{id}/pages/{page}/outline` | viewer and up | 200 `text/plain; charset=utf-8`, the outline (below); header `X-Diagrove-State: <state>` |
| `GET /api/documents/{id}/pages/{page}/elements?ids=a,b` | viewer and up | 200 `{"page":{"key","name","settings"},"elements":[<element>]}` in paint order (back to front, parents before children); with `ids`, only those (an unknown id is 404 `not_found`); header `X-Diagrove-State` |
| `GET /api/documents/{id}/pages/{page}/image?format=png\|svg&scale=<n>&ids=a,b&region=x,y,w,h` | viewer and up | 200 `image/png` or `image/svg+xml`, the page as the viewer draws it; `format` defaults to `png`; `scale` 0.1 to 4, default 1 (PNG only); `ids` limits the picture to the box of those elements, `region` to that box in page coordinates (at most one of the two; both is 400 `invalid`); a picture over 16,000,000 pixels is 413 `too_large`; an empty page or box is a 1 by 1 transparent picture |
| `POST /api/documents/{id}/ops` | editor and up, session or `edit` token | apply a batch (below) |

`<state>` is an opaque string that changes whenever the live document changes and is
equal for equal live states of one document.

An `<element>` is

```json
{"id":"a","kind":"shape"|"edge"|"layer"|"root","parent":"1"|null,"label":"text as stored",
 "text":"label as plain text","style":"rounded=1;html=1;",
 "geometry":{"x":0,"y":0,"width":0,"height":0,"relative":false,"offset":{"x":0,"y":0}|null,
             "points":[{"x":0,"y":0}],"source_point":{"x":0,"y":0}|null,"target_point":null},
 "bounds":{"x":0,"y":0,"width":0,"height":0}|null,
 "source":"a"|null,"target":"b"|null,
 "visible":true,"connectable":true,"collapsed":false,"properties":[["key","value"]]}
```

`geometry` is as stored (relative to the parent, as in the file); `bounds` is the
element's box in page coordinates as drawn, null for layers and the root. `text` is
`label` with markup removed and entities decoded when the style has `html=1`, with
`<br>`, block ends and line breaks as `\n`; otherwise it equals `label`. `source` and
`target` are null for anything but an edge and for an unconnected end.

### Outline (`outline 1`)

One line per element, UTF-8, `\n` line ends, no trailing spaces. The first line is
`outline 1 page <key> "<name>" <width>x<height>` where the size is that of `bounds`
rounded to whole numbers (`0x0` for an empty page). Then the layers in paint order,
each followed by its descendants, depth-first in paint order, indented two spaces per
level below the layer:

```text
outline 1 page p1 "Overview" 460x200
layer 1
  shape a "Receive order" rect @40,40 120x60
  shape g1 "" group @200,40 300x200
    shape b "Valid?" rhombus @220,60 100x80
  edge e1 a -> b "yes"
  edge e2 b -> (410,200)
layer notes "Notes" hidden
  shape n1 "Check with\nfinance" note @600,40 120x80
```

- `layer <id>`, then ` "<name>"` when the layer has a label, then ` hidden` when it is
  not visible.
- `shape <id> "<text>" <kind> @<x>,<y> <w>x<h>`: `text` as in `<element>`; `kind` is
  the style's `shape=` value, else its first bare token (`ellipse`, `rhombus`,
  `swimlane`, `text`, `group`, ...), else `rect`; position and size are `bounds`,
  rounded to whole numbers. Then ` collapsed` and ` hidden` when they apply.
- `edge <id> <source> -> <target>`, then ` "<text>"` when the edge has a label, where
  an end is the terminal's id or `(<x>,<y>)` for an unconnected end (page coordinates,
  whole numbers; `(?)` when it has no point). A label cell on an edge is a `shape`
  line indented under the edge.
- Strings are double-quoted with `\\`, `\"` and `\n` escaped and are cut to 200
  characters (counted before escaping) followed by `…` inside the quotes. Ids are written bare; an id that contains a space, a
  quote or a parenthesis is written as a quoted string.
- Nothing else is written: no style, no waypoints, no properties. An agent that needs
  them asks for `elements`.

### Batch

`POST /api/documents/{id}/ops` with

```json
{"ops":[<operation>, ...], "if_state":"<state>"}
```

- `ops`: 1 to 500 operations in the JSON form of 03 ("JSON form"), each one of the
  operations listed there, or the `Layout` operation below. The `page` field takes a
  page key or `@N`.
- `if_state` is optional: when present and not the current `<state>`, nothing is
  applied and the answer is 409 `conflict`.
- The batch is atomic and is one undo step: either every operation applies, in order,
  or none does. An operation may use ids that an earlier operation of the same batch
  created; a caller-chosen `id`, `group_id` or page `key` that is free is kept as
  given, and null asks for a generated one.
- Success is 200 `{"state":"<state>","created":[{"op":<index>,"id":"<id>"}],"changed":["<id>", ...]}`:
  `created` has one entry per operation that created an element, layer, group or page
  (the id or page key it got), `changed` every element id the batch added or changed,
  without those it removed.
- A refused operation is 422 `invalid` with the body
  `{"error":"invalid","message":"<text>","op":<index>,"code":"<code>"}`, the index
  counted from 0 and `code` one of `no_page`, `page_exists`, `no_element`,
  `element_exists`, `wrong_kind`, `cycle`, `bad_parent`, `not_a_sibling`,
  `bad_terminal`, `root`, `is_layer`, `not_a_layer`, `last_layer`, `last_page`,
  `invalid_value`, `mixed_parents`, `nothing_to_group`, `layout` (the refusals of 03,
  "Operations", plus a layout that cannot run). Malformed JSON, an unknown operation
  or field, an empty or over-long `ops` is 400 `invalid` without `op`.
- A batch whose result breaks a limit of 08 "Limits" (M3-11) or makes the document
  read-only there is refused whole with that section's code; a document that is
  read-only for its size or quota refuses every batch with 403 `forbidden`.
- A viewer, a commenter or a `read` token gets 403 `forbidden`.
- Rate: each batch counts as one save in the buckets of 08 "Limits".

`Layout` arranges shapes and reroutes the edges among them:

```json
{"Layout":{"page":"p1","ids":["a","b"]|null,"algorithm":"layered"|"tree"|"grid",
           "direction":"down"|"right"|"up"|"left","spacing":{"node":40,"rank":60}}}
```

- `ids` null means every top-level shape of the page's visible layers; otherwise the
  named shapes, which must share one parent (`mixed_parents` otherwise). Edges are not
  named: every edge with both ends in the set takes part.
- `direction` defaults to `down`, `spacing` to `{"node":40,"rank":60}`; both spacings
  are 0 to 1000.
- `layered` places shapes in ranks so that every edge of the set that is not part of a
  cycle points in `direction`; `tree` requires the edges of the set to form a forest
  (`layout` refusal otherwise) and centres a parent over its children; `grid` ignores
  edges and fills rows of `ceil(sqrt(n))` shapes in the order given (paint order for
  null).
- After any layout: no two shapes of the set overlap; shapes in one rank are at least
  `node` apart and ranks at least `rank` apart; sizes, labels, styles and the contents
  of containers are unchanged (children move with their container); the top-left of
  the set's box stays where it was; waypoints of the edges that took part are cleared.
  The result is deterministic: the same document and operation give the same
  positions.

### Presence and attribution

- A token that writes through `POST .../ops` is listed to the sockets on the document
  as a participant of kind `agent` (08, "Presence": `join`, with the token) from its
  first batch until 30 s after its last, then `leave`. Its `presence` carries
  `selection` with the ids of `changed` (at most 1,000) and nothing else.
- A session that uses the route is not listed for it.
- The audit log records each batch (document, token or session, number of operations),
  not its content.

### Documents, import and export

Listing, creating, reading, saving, renaming and history are the routes of 08, which
tokens already reach. M4 adds only:

| Method and path | Who | Result |
|---|---|---|
| `GET /api/documents/{id}/export?format=drawio\|svg\|png&page=<page>&scale=<n>` | viewer and up | the live document as `.drawio` text (all pages; `page` not allowed), or one page as SVG or PNG (`page` defaults to `@1`), with `Content-Disposition: attachment` and the document's title as the file name; does not seal |

Excalidraw and Mermaid import, and PDF export, are not in M4.

### MCP

`POST /mcp` (and `GET`, `DELETE` as the transport requires) is an MCP server over
streamable HTTP, protocol revision `2025-06-18`, stateless (no session id is required
and none is issued), authenticated by `Authorization: Bearer <token>` only (a session
cookie is not accepted; without a valid token 401 with `WWW-Authenticate: Bearer`).
It offers tools and nothing else (no resources, prompts or sampling). Each tool is one
route above with the same permissions, limits and errors; a refusal is a tool result
with `isError: true` whose text is the route's JSON error body.

| Tool | Arguments | Route and result |
|---|---|---|
| `list_documents` | none | `GET /api/documents`; JSON text |
| `create_document` | `title`, `content`? (`.drawio` text) | `POST /api/documents`; JSON text |
| `list_pages` | `document` | `GET .../pages`; JSON text |
| `read_outline` | `document`, `page`? (default `@1`) | `GET .../outline`; the outline as text, preceded by a line `state <state>` |
| `read_elements` | `document`, `page`?, `ids`? | `GET .../elements`; JSON text |
| `view_page` | `document`, `page`?, `ids`?, `region`?, `scale`? | `GET .../image?format=png`; an image content block |
| `apply_operations` | `document`, `ops`, `if_state`? | `POST .../ops`; JSON text |
| `export_document` | `document`, `format`, `page`? | `GET .../export`; text for `drawio` and `svg`, an image block for `png` |

Every tool has a JSON Schema for its arguments; `apply_operations` uses the schema
`diagrove ops-schema` prints, extended with `Layout`. Tool descriptions state the
outline format and the operation form briefly enough that an agent needs no other
document.

### Settled at integration (2026-12-24)

Readings fixed when the server, the layout and the judge first met; the builders'
and the judge's pull requests list the questions.

- **Boxes.** A shape's `bounds` is its rectangle; an edge's is the box of its drawn
  route without its label, of its own points when it is not drawn, null without any. A
  page's `bounds` counts visible elements only (not hidden ones, nor those of hidden
  layers) and no stroke or label that reaches outside an element's box. The picture of
  a whole page covers everything painted, so it may be larger than `bounds` by strokes
  and labels; with `ids` it is the union of those elements' `bounds`.
- **Pictures.** A PNG has the page's background colour, white without one; an SVG has
  none; only the empty picture is transparent. `scale` is ignored for SVG. A side over
  16,384 pixels is 413 like the pixel cap.
- **Query values.** A bad value (`scale` out of range, an unknown `format`, a malformed
  `region`, `page` with `format=drawio`, `export` without `format`) is 400 `invalid`;
  an unknown id in `ids` or an unknown page is 404 `not_found`.
- **Batch, order of checks:** authentication and CSRF, access (404), role or scope
  (403), shape of the body (400), rate (429), read-only document (403), `if_state`
  (409, the body also carries the current `state`), operations (422), limits (413).
  A malformed batch does not count in the rate bucket, which is the user's save bucket
  shared by the user's session and tokens. The request body is at most 4 MiB.
- **Batch, limits.** A result whose `.drawio` text is over 10 MB is 413 `too_large`,
  one that takes the owner over the byte quota 413 `quota_exceeded`, and a label,
  style, id, property or page name over its limit (08 V6) 413 `too_large`; all are
  measured at the batch, not at the next seal.
- **Batch, details.** `@N` counts the pages as earlier operations of the batch left
  them. `AddPage` gives one `created` entry, the page key. A terminal that does not
  exist is `no_element`; `bad_terminal` is a terminal that cannot be one (an edge
  connected to itself). In `Layout`, a spacing out of range is 422 `invalid_value`, an
  unknown `algorithm` or `direction` 400.
- **Layout.** `ids` null takes every shape directly under a visible layer, hidden
  shapes included, and leaves out shapes with relative geometry; a named shape with
  relative geometry is `invalid_value`, an unknown id `no_element`, an edge
  `wrong_kind`. An empty set is no error and changes nothing. A rank is a row for
  `down` and `up`, a column for `right` and `left`. `tree` reads the edges as directed:
  a shape with two incoming edges, a cycle or a self-loop is refused. `grid` ignores
  `direction`. Rotation is ignored, and a container named by `ids` is not resized.
- **Presence.** The 30 s run on the server's clock (the test clock moves them). The
  `join` of a first batch carries the selection; its `page` is that of the batch's last
  change. A batch that changes nothing does not list the agent.
- **Audit.** The action is `ops_applied`, the target the document, the detail
  `{"ops":<n>}`; only applied batches are recorded.
- **MCP arguments.** `ids` is an array of strings, `region` an object
  `{"x","y","width","height"}`, `scale` a number. `list_documents` lists the caller's
  own documents; `create_document` without `content` makes one empty page.

## Open questions

- AG1 (deferred past M4): whether agents get a "propose" mode, where changes land as a
  suggestion a person accepts.
- AG2 (closed for M4): auto-layout is Diagrove's own `layout` crate.
- AG3 (open until M4-8): the outline format is `outline 1`; real agents measure its
  token cost and edit accuracy.
- AG5: `Layout` clears waypoints, so an edge that spans several ranks is drawn straight
  and may cross a shape; writing the layout's lanes as waypoints would avoid it.
- AG4: undo of one agent batch by a person from the editor (history restore covers it
  until then).
