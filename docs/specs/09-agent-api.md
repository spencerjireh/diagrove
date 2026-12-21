# 09 Agent API

Status: draft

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

## Open questions

- AG1: Whether agents get a "propose" mode: changes land as a suggestion a person accepts.
- AG2: Layout engine choice for auto-layout; share with the Mermaid layout if possible.
- AG3: Outline format; test with real agents for token cost and edit accuracy.
