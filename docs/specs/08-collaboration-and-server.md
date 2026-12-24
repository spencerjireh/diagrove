# 08 Collaboration and server

Status: draft. Accounts, storage and sharing decided 2026-12-20 (D22 to D27), built and
live since 2026-12-21. The real-time sync contract (sync, presence, version history)
was written 2026-12-21 and is not built yet.

Covers D3, D4, D22 to D28, A2, A3, A10 to A17.

## Order of work

1. Server skeleton: serves the editor and viewer, config, health.
2. Postgres storage.
3. Sign-in and sessions.
4. Documents saved on the server, roles, share links, pending grants; limits and admin.
5. Agent tokens; account export and deletion.
6. Then real-time sync, presence and version history, to "Sync protocol contract",
   "Presence" and "Version history" below.

Steps 1 to 5 give a single-user product with saving and sharing before co-editing.
Until sync exists, a document is saved whole: the client sends the `.drawio` text and
the version it started from, and the server refuses a save made from an older version.

## Server

A single Rust binary (`diagrove-server`) that serves the WASM editor at `/`, the viewer at
`/viewer/`, the HTTP API under `/api/`, sign-in under `/auth/`, share links under `/s/`,
and later the sync WebSocket and the MCP endpoint. Configuration by environment
variables (a file may set the same keys). Shipped as a container image. Runs behind a
reverse proxy for TLS; it trusts `X-Forwarded-For` and `X-Forwarded-Proto` only from
the proxy addresses named in config.

Configuration keys (all `DIAGROVE_` prefixed):

| Key | Meaning |
|---|---|
| `DIAGROVE_PUBLIC_URL` | The URL people use, for example `https://diagrove.example.com`; callback URLs and cookie settings derive from it |
| `DIAGROVE_DATABASE_URL` | Postgres connection string |
| `DIAGROVE_DATA_DIR` | Directory for images when S3 storage is not configured, and other files |
| `DIAGROVE_S3_ENDPOINT`, `DIAGROVE_S3_BUCKET`, `DIAGROVE_S3_REGION`, `DIAGROVE_S3_ACCESS_KEY`, `DIAGROVE_S3_SECRET_KEY` | Optional (D28): store images in S3-compatible storage (SeaweedFS in the compose stack) with path-style addressing; only put, get, head and delete are used. Without `DIAGROVE_S3_ENDPOINT`, images go under `DIAGROVE_DATA_DIR` |
| `DIAGROVE_REDIS_URL` | Optional (D28): keep rate-limit counters in Valkey (or Redis) so they survive restarts and are shared by several servers; without it, counters are in memory |
| `DIAGROVE_STATIC_DIR` | Directory holding the built editor and viewer |
| `DIAGROVE_SESSION_SECRET` | At least 32 random bytes, base64; signs cookies and state values |
| `DIAGROVE_ADMIN_EMAILS` | Comma-separated emails; a verified sign-in with one of them makes that account an admin |
| `DIAGROVE_SIGNUP` | `open`, `invite` or `allowlist` |
| `DIAGROVE_SIGNUP_ALLOW` | With `allowlist`: comma-separated emails and `@domain` entries |
| `DIAGROVE_PUBLIC_LINKS` | `true` (default) or `false`: whether view links work signed out |
| `DIAGROVE_PROVIDERS` | Comma-separated provider ids, for example `github,google` |
| `DIAGROVE_PROVIDER_<ID>_KIND` | `oidc` or `github` |
| `DIAGROVE_PROVIDER_<ID>_ISSUER` | OIDC issuer URL (discovery is used); not for `github` |
| `DIAGROVE_PROVIDER_<ID>_CLIENT_ID`, `..._CLIENT_SECRET` | The OAuth client |
| `DIAGROVE_PROVIDER_<ID>_NAME` | Display name on the sign-in buttons |
| `DIAGROVE_PROVIDER_<ID>_AUTH_URL`, `..._API_URL` | Only for `github`: base URLs for `/login/oauth/authorize` and `/login/oauth/access_token` (default `https://github.com`) and for `/user` and `/user/emails` (default `https://api.github.com`); lets a test point at a fake |
| `DIAGROVE_RATE_<BUCKET>` | `<count>/<seconds>` for buckets `AUTH`, `CREATE`, `SAVE`, `UPLOAD`, `SHARE`, `TOKEN`, `SYNC` (new sync sockets, fifth amendment; default `60/60`) and `EXPORT` (account exports per user, sixth amendment; default `3/3600`); `DIAGROVE_RATE_IP` for the per-IP limit across all API requests. Defaults in `crates/server/README.md` |
| `DIAGROVE_TEST_CLOCK` | `1` enables the test routes (`/api/test/clock`, `/api/test/purge`, `/api/test/audit`); the server refuses to start with it unless the host of `DIAGROVE_PUBLIC_URL` is `localhost`, `127.0.0.1` or `[::1]`. Otherwise those routes are 404 |
| `DIAGROVE_QUOTA_DOCUMENTS`, `DIAGROVE_QUOTA_BYTES` | Per-user limits (defaults 200 and 500 MB) |
| `DIAGROVE_HISTORY_VERSIONS` | Most versions kept per document, at least 2 (default 100): version 1 and the newest others ("Limits") |
| `DIAGROVE_TRUSTED_PROXIES` | Addresses or ranges whose forwarding headers are believed; the entry `cloudflare` adds Cloudflare's published ranges, and a request handed on by one of them takes its client address from `CF-Connecting-IP` (DP-12 F2) |

Admin changes to signup mode and blocked domains made in the app are stored in the
database and take precedence over the environment values.

## Storage

- Postgres (D25), through `sqlx`, with migrations kept in the repository and applied at
  start. One database per environment.
- Tables (first version): users, identities (provider, subject, email, verified),
  sessions, documents (owner, title, current version, size, deleted-at), document
  versions (the `.drawio` text per save, kept for history), grants (document, user or
  pending email, role), links (document, role, expiry, revoked), tokens, quotas used,
  blocked domains, settings, audit log.
- Images: stored content-addressed (SHA-256) in S3 storage when configured, otherwise under
  `DIAGROVE_DATA_DIR`, referenced from
  documents; counted against the owner's quota.
- With sync: per document the CRDT state, an append-only update log and periodic
  snapshots ("Persistence" under "Sync protocol contract"); version history with named
  versions and automatic checkpoints; restore creates a new version and never rewrites
  history ("Version history").
- Backup and restore are documented procedures (docs/deploy.md) and the restore is
  tested before signup opens on an instance that has users.

## Identity

- OAuth only (D22). A provider is either standard OpenID Connect (Google, Microsoft,
  Authentik, Keycloak and any other issuer, by discovery) or GitHub (OAuth with its own
  user and email endpoints, since GitHub is not an OIDC provider).
- An OIDC issuer must use HTTPS, except an issuer on a loopback host (`127.0.0.1`,
  `[::1]`, `localhost`), which may use plain HTTP (for local tests).
- Authorization code flow with PKCE (S256), a `state` value bound to the browser by a
  short-lived signed cookie, and for OIDC a `nonce` checked in the ID token. The ID
  token's signature, issuer, audience, expiry and nonce are checked.
- An identity is (provider id, subject). Its email counts only when the provider marks
  it verified: OIDC `email_verified: true`; GitHub's primary email with
  `verified: true` from the user emails endpoint.
- Accounts are keyed by the identity, not the email. A first sign-in with a new
  identity whose verified email belongs to an existing account links to that account.
  An identity without a verified email cannot create or link an account. Linking an
  identity with a different email needs an explicit "link account" step started while
  signed in.
- No passwords, no email sign-in links and no outgoing mail in this phase.

## Signup

- Modes (D23), per instance: `open` (any verified account), `invite` (only emails with
  a pending grant, an admin's invite (`/api/admin/invites`), or in the admin list), `allowlist` (emails and
  `@domain` entries in `DIAGROVE_SIGNUP_ALLOW`, plus everyone `invite` admits).
- Blocked domains refuse signup and sign-in for emails on them; existing accounts on a
  newly blocked domain are disabled.
- The first verified sign-in with an email in `DIAGROVE_ADMIN_EMAILS` makes that account
  an admin; the admin list is the only way to become admin in this phase. There is no
  setup screen.
- A refused signup shows a page that says why (invite only, domain blocked, email not
  verified) and creates nothing.

## Sessions

- A random session id in a cookie `diagrove_session`: `HttpOnly`, `Secure`,
  `SameSite=Lax`, `Path=/`, no `Domain`. The session row holds the user, created,
  last seen, IP and user agent. Idle expiry 14 days, absolute 30 days.
- Sign-out deletes the session row. Disabling an account deletes its sessions.
- No tokens in browser storage; the browser API uses the cookie only.
- Every state-changing request from a browser (any method other than GET, HEAD,
  OPTIONS) must carry the header `X-Diagrove-CSRF` equal to the value from
  `GET /api/me` (`csrf`), and an `Origin` equal to `DIAGROVE_PUBLIC_URL` when the browser
  sends one. Requests authenticated by an agent token are exempt.

## Roles and sharing

- Each user has a personal space: the documents they own (D24). No workspaces or
  folders.
- Roles on a document, strongest first: `owner` (one, the creator), `editor`,
  `commenter` (reserved; behaves as viewer until comments exist), `viewer`.

| Action | owner | editor | viewer, commenter | view link, signed out |
|---|---|---|---|---|
| Read the document | yes | yes | yes | yes, if public links are on |
| Save a new version | yes | yes | no | no |
| Rename | yes | yes | no | no |
| See who has access | yes | yes | no | no |
| Add, change, remove grants | yes | no | no | no |
| Create and revoke links | yes | no | no | no |
| Delete | yes | no | no | no |

- Grants are to a user or to an email without an account (pending). A pending grant
  becomes a user grant at the first verified sign-in with that email.
- Links: a random 32-byte id, role `viewer` or `editor`, optional expiry, revocable. A
  view link opens the document read-only to anyone when public links are on. An edit
  link requires sign-in and then gives the signed-in user an `editor` grant.
- A disabled or deleted user's grants stop working at once. A document whose owner is
  disabled is readable by no one but admins.
- Not found and not allowed answer the same (404) to anyone without at least viewer
  access, so document ids cannot be probed.

## Limits

- Quotas per user: owned documents and total bytes: the text of every stored version
  of every owned document (history included, not only the current version) plus
  images. Exceeding either refuses the request with `quota_exceeded` and changes
  nothing. `usage.bytes` in `GET /api/me` reports the same total (DP-12 F1, 2026-12-21).
- History per document: at most `DIAGROVE_HISTORY_VERSIONS` versions (default 100) are
  stored, version 1 and the newest others; a save that goes past the cap removes the
  oldest of the others in the same transaction, and the quota check counts the bytes
  it removes as freed. Version history (A12, "Retention") thins within this cap.
- Maximum `.drawio` size per save: 10 MB; image upload 10 MB; beyond either, 413
  `too_large`.
- Rate limits per user and per client IP, with separate buckets for sign-in starts and
  callbacks, document creation, saves, uploads, share changes, account exports and
token use. A request
  made with an agent token counts in its token's bucket and also in its user's
  per-user bucket for the action (creation, saves, uploads), so several tokens of one
  user share that user's limits (DP-12 F1). A limited request gets 429 with
  `Retry-After`.
- Request body size is capped before parsing.

## Admin

Admins can list and search users, see a user's usage, disable and re-enable an account,
delete an account's content, change the signup mode, and add and remove blocked
domains. Admin actions are audited. Admins cannot read private documents through the
UI in this phase; deleting content does not require reading it.

## Account export and deletion

- Export: a zip of every owned document as `.drawio` plus its images, written on
  request and streamed to the user as it is written (one document or image in memory
  at a time), at most `DIAGROVE_RATE_EXPORT` per user (default 3 an hour; DP-12 F4).
- Deletion: the user confirms by typing their email. The account is disabled at once
  (sessions, tokens and links stop working, grants to them stop), and owned documents
  are deleted 30 days later by a purge job; documents of others they had access to are
  untouched. Within the 30 days an admin can restore the account.

## Audit

An append-only audit table: sign-in success and failure (with reason), sign-out,
account linked, signup refused, account disabled and deleted, grant and link changes,
token created, used (first use per day) and revoked, admin actions. Each row: a sequence number, time,
actor (user, token or anonymous), IP (from `X-Forwarded-For` only when the peer is a
trusted proxy, or from `CF-Connecting-IP` when the request came through a trusted
Cloudflare address), action, target, detail. Kept 1 year.

Action names (fixed; tests and tools rely on them):

| action | when | target | detail |
|---|---|---|---|
| `sign_in` | session created | user id | |
| `sign_in_failed` | a refused callback that is not a refused signup | null or user id | `{"reason"}` |
| `signup_refused` | signup refused (`signup_closed`, `domain_blocked`, `email_unverified` for a new identity) | null | `{"reason"}` |
| `sign_out` | logout | user id | |
| `account_linked` | an identity added to an existing account | user id | |
| `account_disabled`, `account_enabled` | admin disable or enable; deletion and blocked domain also disable | user id | |
| `account_deleted` | `DELETE /api/me` | user id | |
| `grant_added`, `grant_changed`, `grant_removed` | grant routes | document id | |
| `link_created`, `link_revoked` | link routes | document id | |
| `token_created`, `token_revoked` | token routes | token id | |
| `token_used` | first use of a token per UTC day of the server's clock | token id | |
| `invite_created`, `invite_deleted` | admin invite routes | invite id | |
| `admin_settings_changed`, `admin_domain_blocked`, `admin_domain_unblocked`, `admin_content_deleted` | admin routes | settings, domain or user id | |
| `version_restored` | restore route (fifth amendment) | document id | `{"from","version"}` |

## HTTP API contract

Amended 2026-12-20 (second amendment, from building the server): GitHub base URLs,
rate-limit and test-clock keys; versions are integers; titles in headers are
percent-encoded; admin invites; precise status for tokens and size caps; order of
checks; small JSON shapes (all below). Third amendment, from the judge: test clock and
audit routes, fixed audit action names, plain-HTTP OIDC issuers on loopback hosts only.
Fourth amendment, 2026-12-21, from the judge's first run against the server (26 cases
the contract did not decide): dead tokens on public routes, and which document routes a
token may use (the two token conventions marked "fourth" below; 09 "Tokens").

Sixth amendment, 2026-12-21, from the security review (DP-12; additions only, no
route changes its shape): the rate bucket `EXPORT` on `POST /api/me/export` (429
`rate_limited` with `Retry-After` when exceeded); the export response is streamed
as it is written, with its exact `Content-Length` known up front; the raw-content
headers on routes that return `.drawio` text ("Security"); `form-action 'self'` in the
CSP; creation, saves and uploads made with a token also count in the user's buckets
("Limits"); SVG images carry a policy that also blocks external fetches.

Seventh amendment, 2026-12-21, from building and judging M3-10 (owner's decisions;
one route added, no route changes its shape): `GET /api/links/{link}/images/{hash}`
for view-link holders; who may bring an image into a document ("Images (M3-10)");
how images count against quota; the read-back rule for files with repeated ids
("Whole-document saves alongside live sessions").

Fifth amendment, 2026-12-21, for real-time sync (M3-21; additions only, no existing route changes its
shape): the sync WebSocket routes, the version history routes, two test routes, the
error code `busy`, the rate bucket `SYNC` and the audit action `version_restored`, in
the tables marked "fifth" below. Routes that return content or a `version` seal live
edits first ("Whole-document saves alongside live sessions").

Conventions:
- A document `version` is a JSON integer starting at 1; `ETag` and `If-Match` carry it
  quoted (`"3"`).
- `X-Diagrove-Title` is percent-encoded UTF-8 in both directions; plain ASCII passes
  unchanged.
- Order of checks on a state-changing browser request: no session gives 401, then the
  CSRF header and `Origin` give 403 `csrf`, then the route's own checks.
- Tokens: a token on a session-only route gives 403 `forbidden`; a token whose user is
  disabled gives 403 `disabled`; a revoked, expired or unknown token gives 401
  `unauthenticated`. With a token, `GET /api/me` returns `csrf: null`.
- Tokens on public routes (fourth): a route open to anyone (`/healthz`,
  `/version.json`, `/auth/providers`, `/auth/{provider}/start`, `/s/{link}`,
  `/api/links/{link}/document`) ignores the `Authorization` header, so a revoked,
  expired or unknown token there is answered as for a signed-out caller, not 401.
- Token reach on documents (fourth): an `edit` token covering all of its user's
  documents may create; a token limited to a list of documents may not (403
  `forbidden`). An `edit` token may rename a document it covers and its user may edit.
  No token may delete a document or read its grants or links (403 `forbidden`); those
  stay with a signed-in session.
- Grants never list the owner. A grant to the owner's own email, or a second grant for
  an email already granted on the document, gives 409 `conflict`. Grant roles:
  `editor`, `commenter`, `viewer`.

Amended 2026-12-20 (first amendment, from building the editor): link start returns the
URL instead of a redirect; `/auth/refused` and view links serve the editor's page; edit
links land on `/?doc=<id>`; the link document carries its title. The editor's page loads
its scripts by absolute path so it works at any of these paths, and opens `?doc=<id>`
on load.

The browser client, agent tokens (M4) and the independent judge (12-evals, "Accounts and
permissions") all use this contract. Bodies are JSON (`Content-Type:
application/json`) except document content, which is `.drawio` text
(`application/xml`). Ids are opaque strings. Times are RFC 3339 UTC.

Errors: the status code plus a body `{"error": "<code>", "message": "<text>"}`. Codes:
`unauthenticated` (401), `forbidden` (403, only where the caller already has access to
the resource, see "Not found and not allowed"), `not_found` (404), `conflict` (409),
`invalid` (400 or 422; also 428 for a save without `If-Match`), `quota_exceeded`
(413, a per-user quota), `too_large` (413, a size cap on one request), `rate_limited` (429, with
`Retry-After`), `csrf` (403), `disabled` (403, account disabled), `busy` (503, with
`Retry-After`: a sync socket over its capacity; fifth amendment).

Authentication: the session cookie, or `Authorization: Bearer <token>` with an agent
token (09, "Tokens"). Routes marked "session" refuse tokens.

### Sign-in

| Method and path | Who | Result |
|---|---|---|
| `GET /auth/providers` | anyone | `[{"id","name"}]` of configured providers |
| `GET /auth/{provider}/start?return_to=<path>` | anyone | 302 to the provider; `return_to` must be a local path |
| `GET /auth/{provider}/callback?code&state` | the provider | 302 to `return_to` with the session cookie set, or to `/auth/refused?reason=<code>` |
| `GET /auth/refused?reason=<code>` | anyone | the editor's page (its `index.html`), which reads the reason from the address and shows it |
| `POST /auth/{provider}/link/start` | session | 200 `{"url"}`: the provider's authorize URL; the client navigates to it (a fetch cannot follow a redirect it needs to read, and a form cannot send the CSRF header) |
| `POST /auth/logout` | session | 204, cookie cleared |
| `GET /api/me` | session or token | `{"id","email","name","avatar_url","admin","csrf","identities":[{"provider","email"}],"usage":{"documents","bytes"},"quota":{"documents","bytes"}}`; signed out: 401 |

Refusal reasons: `email_unverified`, `signup_closed`, `domain_blocked`, `disabled`,
`state_invalid`, `provider_error`.

### Documents

| Method and path | Who | Result |
|---|---|---|
| `GET /api/documents?scope=owned\|shared` | session or token | `[{"id","title","owner":{"id","name"},"role","version","updated_at","size"}]`, newest first |
| `POST /api/documents` | session or token (edit) | body `.drawio` text, header `X-Diagrove-Title`; 201 `{"id","version"}` |
| `GET /api/documents/{id}` | viewer and up | 200 `.drawio` text; headers `ETag: "<version>"`, `X-Diagrove-Role`, `X-Diagrove-Title`, and the raw-content headers (sixth amendment) |
| `GET /api/documents/{id}/meta` | viewer and up | `{"id","title","owner","role","version","updated_at","size"}` |
| `PUT /api/documents/{id}` | editor and up | body `.drawio` text, header `If-Match: "<version>"` required; 200 `{"version"}`; 409 `conflict` with `{"current_version"}` when stale; 428 without `If-Match` |
| `PATCH /api/documents/{id}` | editor and up | `{"title"}`; 200 meta |
| `DELETE /api/documents/{id}` | owner | 204 |
| `POST /api/documents/{id}/images` | editor and up | image bytes (PNG, JPEG, GIF, WebP, SVG); 201 `{"hash","url"}` |
| `GET /api/images/{hash}` | viewer of a document that references it | the image; SVG served as `image/svg+xml` with `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox` (sandboxed, no external fetches; sixth amendment) |

### Sync and history (fifth amendment)

| Method and path | Who | Result |
|---|---|---|
| `GET /api/documents/{id}/sync` | viewer and up, session or token | WebSocket upgrade, subprotocol `diagrove-sync.1`; refusals as HTTP errors in the order given under "Route and authentication" |
| `GET /api/links/{link}/sync` | anyone, for a live view link | read-only WebSocket upgrade, as above |
| `GET /api/documents/{id}/versions?before=<version>&limit=<n>` | editor and up, session or token | `[{"version","kind":"create"\|"save"\|"restore"\|"auto","name","restored_from","created_at","size","authors":[{"user":{"id","name"}\|null,"token":{"id","name"}\|null,"agent"}]}]`, retained versions only, newest first, versions below `before` when given; `limit` 1 to 200, default 50; seals live edits first |
| `GET /api/documents/{id}/versions/{version}` | editor and up, session or token | 200 the version's `.drawio` text with `ETag: "<version>"`; 404 for a version that never existed or was thinned |
| `POST /api/documents/{id}/versions` | editor and up, session or `edit` token | `{"name"}` (1 to 200 characters after trimming); seals live edits if any and names the latest version (renaming it if it had a name); 201 with the version object when a version was sealed, 200 when the latest version was only named |
| `PATCH /api/documents/{id}/versions/{version}` | editor and up, session or `edit` token | `{"name": "<text>" \| null}`; 200 version object; null removes the name (the version may then be thinned) |
| `POST /api/documents/{id}/versions/{version}/restore` | editor and up, session or `edit` token | no body; 201 `{"version"}`, a new version of kind `restore` whose content is that of `{version}`; live sockets receive it as an update; audited `version_restored`; rate bucket `SAVE` |

Viewers and commenters get 403 `forbidden` on the history routes (they have access to
the document). Naming and restoring are state-changing: CSRF rules apply to sessions.

### Sharing

| Method and path | Who | Result |
|---|---|---|
| `GET /api/documents/{id}/grants` | editor and up | `[{"id","user":{"id","name","email"}\|null,"email","role","pending"}]` |
| `POST /api/documents/{id}/grants` | owner | `{"email","role"}`; 201 grant (pending when no account has that verified email) |
| `PATCH /api/documents/{id}/grants/{grant}` | owner | `{"role"}`; 200 grant |
| `DELETE /api/documents/{id}/grants/{grant}` | owner | 204 |
| `GET /api/documents/{id}/links` | owner | `[{"id","url","role","expires_at","revoked"}]` |
| `POST /api/documents/{id}/links` | owner | `{"role","expires_at"?}`; 201 link |
| `DELETE /api/documents/{id}/links/{link}` | owner | 204 (revokes) |
| `GET /s/{link}` | anyone | view link: the editor's page (its `index.html`), which loads `GET /api/links/{link}/document` and opens it read-only; edit link: sign-in if needed (302 to `/auth/{provider}/start` is not possible without a choice, so 302 to `/?signin=1&return_to=/s/{link}`), then an editor grant and 302 to `/?doc=<id>`; a revoked, expired or unknown link: 404 |
| `GET /api/links/{link}/document` | anyone, for a live view link | the `.drawio` text read-only, with header `X-Diagrove-Title` and the raw-content headers (sixth amendment) |
| `GET /api/links/{link}/images/{hash}` | anyone, for a live view link (seventh amendment) | an image in the image set of the link's document, with the same headers as `GET /api/images/{hash}`; an edit link, a revoked, expired or unknown link, or a hash not in the set: 404 |

### Tokens

| Method and path | Who | Result |
|---|---|---|
| `GET /api/tokens` | session | `[{"id","name","scope","documents","created_at","last_used_at","expires_at"}]` |
| `POST /api/tokens` | session | `{"name","scope":"read"\|"edit","documents":null\|[ids],"expires_at"?}`; 201 with `"token"` shown once |
| `DELETE /api/tokens/{id}` | session | 204 |

### Account

| Method and path | Who | Result |
|---|---|---|
| `POST /api/me/export` | session | 200 zip of owned documents and images, streamed; rate bucket `EXPORT` (sixth amendment) |
| `DELETE /api/me` | session | body `{"confirm_email"}`; 204; account disabled, purge in 30 days |

### Admin

| Method and path | Who | Result |
|---|---|---|
| `GET /api/admin/users?q=` | admin session | `[{"id","email","name","admin","disabled","created_at","usage"}]` |
| `POST /api/admin/users/{id}/disable`, `/enable` | admin session | 204 |
| `DELETE /api/admin/users/{id}/content` | admin session | 204, owned documents and images deleted |
| `GET`, `PUT /api/admin/settings` | admin session | `{"signup","signup_allow":[strings],"public_links"}` |
| `GET /api/admin/invites`; `POST /api/admin/invites`; `DELETE /api/admin/invites/{id}` | admin session | `[{"id","email","created_at","used_at"}]`; body `{"email"}`, 201 invite; 204. An invite lets that verified email sign up in `invite` mode |
| `GET`, `POST /api/admin/blocked-domains`; `DELETE /api/admin/blocked-domains/{domain}` | admin session | `[{"domain","created_at"}]`; body `{"domain"}`, 201; 204 |

### Service

| Method and path | Who | Result |
|---|---|---|
| `GET /healthz` | anyone | 200 `ok` when the database answers, else 503 |
| `GET /version.json` | anyone | `{"commit","built"}` |
| `GET /api/test/clock` | only with `DIAGROVE_TEST_CLOCK=1`; no authentication or CSRF | 200 `{"now"}`, the server's clock |
| `POST /api/test/clock` | same | body `{"advance_seconds"}`; 200 `{"now"}`. Every time rule uses this clock (session idle and absolute expiry, token and link expiry, the purge, the token-use day); jobs due at the new time have run before the reply |
| `POST /api/test/purge` | same | runs the purge job now; 204 |
| `GET /api/test/documents/{id}/storage` | same (fifth) | 200 `{"log_seq","snapshot_seq","log_rows","log_bytes","snapshot_bytes","trimmed","sockets","version","unsealed"}`: the document's sync storage as "Persistence" describes it; `unsealed` is true when updates were accepted after the latest version |
| `POST /api/test/documents/{id}/compact` | same (fifth) | runs compaction now, and the history trim when its conditions hold apart from the 10 minutes without sockets; 200 storage as above |
| `GET /api/test/audit?after=<seq>` | same | 200 `{"rows":[{"seq","time","actor":{"kind":"user"\|"token"\|"anonymous","id"},"ip","action","target","detail"}]}`, rows with `seq > after`, ascending; for a token actor `id` is the token id |

## Sync protocol contract

Written 2026-12-21 (M3-21) before any of it is built, for three readers who do not see
each other's work: the server builder (M3-3, M3-4, M3-9 to M3-11), the editor builder
(M3-24) and the independent judge (EV-19, EV-31 in 12-evals). Where this section says
"must", the judge checks it. Owner choices taken as defaults are assumptions A10 to
A17 in 00-overview.

### Model

- One document, one CRDT (Loro 1.x, DM1), laid out as schema 1 of 03-document-model
  ("Storage layout"). The server holds the authoritative copy of the CRDT state for
  persistence, access control and validation; it does not resolve conflicts, which the
  CRDT does the same way on every replica.
- Every participant (an editor tab, an agent's connection, the server's own writes)
  writes under a Loro peer id that the server issued for that document (see "Peers").
  A change is attributed through its peer id to a user, and to a token when an agent
  made it.
- The server orders the updates it accepts for a document in a log with a sequence
  number (`log_seq`, an integer from 1, one per accepted update that added anything).
  An update is acknowledged only after its log row is committed to Postgres.
- What the HTTP API calls a document's content and `version` is the text of its latest
  sealed version (see "Version history"); the live CRDT state is sealed into a new
  version before any HTTP read that would otherwise be stale.

### Route and authentication

| Route | Who | Role on the socket |
|---|---|---|
| `GET /api/documents/{id}/sync` | session or token, viewer and up | the caller's role on the document; `read` tokens are read-only |
| `GET /api/links/{link}/sync` | anyone, for a live view link (as `GET /api/links/{link}/document`) | `viewer`, read-only, anonymous unless signed in |

A WebSocket upgrade (RFC 6455) with the subprotocol `diagrove-sync.1` in
`Sec-WebSocket-Protocol`; the server echoes it. Before upgrading, the server checks in
this order and answers a refusal as an ordinary HTTP error of the contract (status and
`{"error","message"}` body), never upgrading:

1. Not a WebSocket upgrade, or `diagrove-sync.1` not offered: 400 `invalid`.
2. Authentication as for any route: a session cookie or `Authorization: Bearer`. The
   document route without either: 401 `unauthenticated`. A revoked, expired or unknown
   token: 401; a disabled user: 403 `disabled`. The link route ignores a dead token
   (fourth amendment) and treats an absent session as signed out.
3. Origin. A request carrying an `Origin` header must have it equal to
   `DIAGROVE_PUBLIC_URL`, on both routes; a request authenticated by the session cookie
   must carry one. Otherwise 403 `csrf`. This replaces the `X-Diagrove-CSRF` header,
   which a browser cannot set on a WebSocket. Token requests without `Origin` pass.
4. Access as for `GET /api/documents/{id}` (or the link's document): no access, a
   token not covering the document, a revoked or expired link: 404 `not_found`.
5. Rate: the `SYNC` bucket (`DIAGROVE_RATE_SYNC`, default `60/60` per user, or per IP
   for anonymous callers): 429 `rate_limited` with `Retry-After`.
6. Capacity: more than 50 open sockets on the document, or more than 20 open sockets
   for the user (or token) across the instance: 503 `busy` with `Retry-After` (new
   error code, fifth amendment).

A browser cannot read the status of a refused upgrade; the editor learns the reason by
calling `GET /api/documents/{id}/meta` (or `GET /api/links/{link}/document`) after a
failed upgrade.

A token connection is an agent (`kind: "agent"`) and counts as a use of the token (the
first use per day is audited as `token_used`). A token's role on the socket is the
smaller of its scope and its user's role: an `edit` token covering the document whose
user is editor or owner writes; anything else is read-only.

### Frames

Text frames carry one JSON object (UTF-8, at most 64 KiB) with a string field `type`.
Binary frames carry CRDT bytes behind a one-byte tag; integers are big-endian.

| Tag | Direction | Layout | Meaning |
|---|---|---|---|
| `0x01` update | client to server | `01`, `seq` u32, Loro update bytes | A client update; `seq` is 1 for the first update frame on this socket and increases by exactly 1 per update frame |
| `0x01` update | server to client | `01`, `log_seq` u64, Loro update bytes | An accepted update from another participant or from the server's own writes, in `log_seq` order |
| `0x02` sync | server to client | `02`, Loro bytes | The catch-up after `welcome`: an update, or a snapshot when the client sent no `vv` |

Any other tag, a binary frame shorter than its header, invalid JSON, an unknown `type`,
a field of the wrong type, or a frame out of the order below closes the socket with 4400.
Unknown extra fields in JSON objects are ignored, so later versions can add fields.

Encodings: a version vector (`vv`) is the bytes of Loro's `VersionVector::encode`
(what `Replica::version()` returns) in standard base64 with padding (RFC 4648 section
4). A peer id is a decimal string (it is a 64-bit integer, which JSON numbers cannot
carry exactly). Times are RFC 3339 UTC. Update bytes are Loro's
`ExportMode::updates` encoding; a client must never send a snapshot.

### Handshake

1. The client sends, within 10 s of the upgrade (else close 4408):
   `{"type":"hello","protocol":1,"vv":<base64>|null,"peer":"<decimal>"|null,"client":"<name/version>"}`.
   `vv` and `peer` are those of the replica the client already holds, or both null for
   a fresh replica (one of them null and the other not: 4400). `protocol` other than 1:
   close 4426. `client` is at most 100 characters, for logs only.
2. The server checks `peer` (see "Peers"; a peer it cannot accept closes 4409 `peer`),
   and answers with `welcome`:

```json
{"type":"welcome","protocol":1,"crdt":"loro-1","schema":1,
 "session":"<id>","peer":"<decimal>"|null,
 "role":"owner"|"editor"|"commenter"|"viewer","readonly":false,"readonly_reason":null,
 "version":7,"log_seq":1234,"vv":"<base64>",
 "me":<participant>|null,"participants":[<participant>],
 "limits":{"update_bytes":4194304,"text_bytes":65536,"updates_per_second":30,
           "presence_per_second":20,"elements":50000,"grace_seconds":10}}
```

   `peer` is the peer the client must write under: the one it sent if accepted, or a
   new one; null for an anonymous connection (it can never write). `readonly` is true
   when the socket may not write; `readonly_reason` is then `role` (viewer, commenter,
   anonymous), `token` (a read token or a token whose user cannot edit),
   `quota_exceeded` or `too_large` (see "Limits"). `version` is the document's latest
   sealed version, `log_seq` the last accepted update, `vv` the server's version vector
   after the catch-up below. `schema` is `meta.schema` of the stored state; a client
   that reads only older schemas must stop and ask the person to reload the page.
   `me` is the connection's own participant entry (null when anonymous).
3. Immediately after `welcome` the server sends one `0x02` sync frame: everything it has
   that the client's `vv` lacks (`updates_since(vv)`), or the whole state (a snapshot,
   full or shallow at the server's choice) when `vv` was null. A client whose `vv` is
   older than the server's history trim point (see "Persistence") is closed 4409
   `reset` instead.
4. The client imports the sync frame, then sends as `0x01` frames everything it has that
   the server's `vv` lacks (its unsent changes; `updates_since(welcome.vv)`), if any.
   From then on both sides stream updates. The client must not send an update frame or
   `presence` before it has received `welcome` (4400).

The client's own changes are not echoed back to it; it learns of their fate from `ack`,
`nack` or `reject`.

### Updates, acks and nacks

Every client update frame gets exactly one answer, in `seq` order: `ack`, `nack`, or
`reject` (which is followed by the close). The server processes a socket's frames one at
a time in arrival order, and a document's updates from all sockets one at a time.

```json
{"type":"ack","seq":17,"log_seq":1240}
{"type":"nack","seq":18,"code":"gap","vv":"<base64>"}
{"type":"reject","seq":19,"code":"invalid","message":"<text>"}
```

- `ack`: the update is durable and has been broadcast. `log_seq` is its place in the
  log, or null when it added nothing the server did not already have (a duplicate or
  a resend after a lost ack); such an update is neither logged nor broadcast.
- `nack` with `code` `gap`: the update depends on changes the server does not have (it
  would be left pending by Loro). Nothing was stored. `vv` is the server's version
  vector; the client resends `updates_since(vv)`. A nack is not an error and the socket
  stays open; later frames are judged on their own.
- `reject`: the update was refused (codes below). Nothing of it was stored or broadcast,
  then or later (A15). The server closes the socket with 4409 `reset` right after, processes
  no further frame from it, and retires the peer. The client must discard its replica
  and undo history, reconnect with `vv` and `peer` null, and tell the person that an
  edit was refused and that their unsent changes since it were discarded. It must not
  replay those changes automatically.

Order of checks on a client update frame (the first that fails decides):

1. Frame size over `limits.update_bytes` (4 MiB): close 4413, no answer.
2. The socket is read-only (`role`, `token`): `reject` `forbidden`. The document is
   read-only for everyone (`quota_exceeded`, `too_large`): `reject` with that code.
3. The bytes are not a Loro update (`LoroDoc::decode_import_blob_meta` fails, or names a
   snapshot or shallow snapshot): `reject` `invalid`.
4. A change in the update is authored by a peer other than the socket's: `reject`
   `peer`.
5. The update would be left pending: `nack` `gap`.
6. Content (V1 to V6 below): `reject` `invalid`, with a message naming the rule.
7. Size of the result (V7): `reject` `too_large`.

Then the server appends the log row, commits, imports into the live state, sends the
`ack`, and broadcasts the update to every other socket on the document (including
read-only ones) as a `0x01` frame with its `log_seq`.

### Validation

The server checks every operation the update contains, not only those that win their
last-writer-wins race (for example by importing into a staging copy of the state and
reading the update's changes in Loro's JSON change form, `export_json_updates` between
the version vectors before and after). The rules are the storage layout of
03-document-model and `crates/replica/src/schema.rs`, schema 1; a shared function in
`diagrove-replica` (M3-23) applies them so the server and tests use one definition. An
update that breaks any rule is rejected whole.

- V1 Containers: writes only to the root containers `meta`, `pages`, `page:<cid>` and
  `tree:<cid>`, and to the containers schema 1 nests in them (a node's data map, its
  `label` text, its `style` and `props` maps, `props0`), with the container kinds of
  the layout. `<cid>` must be the container id of a page key present in `pages` (as
  `true` or `false`) once the update is applied.
- V2 Keys and types: only the keys of schema 1 at each level, each with its type:
  strings where the layout has strings, finite numbers where it has numbers (no NaN or
  infinity), the lists of the given lengths (`pos`, `size`, `off`, `sp`, `tp` two
  numbers; `alt` four; `pts` an even count), booleans for flags, `k` one of 0, 1, 2, style map entries a string, `true`,
  null or `[value, ord, append]`, page settings with the types of `PageSettings`. A
  style key or value that could not be printed in a style string (`;` anywhere, `=` in
  a key) is refused, as `SetStyle` refuses it. A negative width or height in `size`
  or `alt` is accepted (eighth amendment): a `.drawio` file may carry one, and a
  client that undoes or scales such a shape writes it back.
- V3 Schema: `meta.schema` is never written by a client. Only the server's migration
  writes it.
- V4 Write once: a node's `id`, `k` and `pt`, and a page map's `pt` and `root`, once
  written are never deleted or set to a different value (writing the same value again,
  as undo and redo may, is allowed); `meta.pt` is never written by a client.
- V5 Tree shape: a page's root node (the node at the top of the page's tree whose
  element id the page map's `root` names) is never moved or deleted by a client. A node
  directly under a page's root has `k` 0 (a layer); a node with `k` 0 is the root or
  directly under it; any other node at the top of a page's tree must carry `praw` (an
  imported element whose parent names no element, 03 "Invariants"). Checked on every
  node the update creates or moves. Removing a page is writing `false` to `pages`.
- V6 Text: a label is at most 1 MiB of UTF-8 and a style string, an element id, a
  property key or value, or a page name at most 64 KiB after the update.
- V7 Size: after the update the document has at most 50,000 elements, and its encoded
  state (last snapshot plus log since) is at most 64 MiB.

Not checked, because concurrent honest edits produce them (03, "Invariants"): an edge
terminal naming an element that no longer exists, an edge whose parent is not the
common ancestor of its ends, a parent smaller than its children, duplicate element ids
(resolved on read). Operation-level rules that need the whole page (`OpError`) are the
client's; the server's rules are the ones a malicious client could break and an honest
one never does.

### Peers

- The server issues peer ids: random 64-bit values from a secure generator, not 0 and
  not `u64::MAX`, unique per document, stored with the principal (user, token, or
  server) and how it was issued (`sync`, `save`, `restore`, `import`, `migrate`).
- A `hello` with a `peer` is accepted only when the server issued that peer for this
  document to the same principal (the same user on a session, the same token on a
  token) and has not retired it; otherwise close 4409 `peer`. A `hello` with null
  `peer` gets a new one.
- A client keeps one peer for the life of its replica (across reconnects, so its unsent
  changes keep their author) and takes a new one only after a reset. A peer is retired
  when an update under it is rejected: the rejected changes used counters that no other
  replica will ever see, and later changes under it would wait for them forever.
- The server's own writes (a whole-document save, a restore, building the CRDT from a
  `.drawio` version, a migration) each use a fresh peer issued to the caller who caused
  them, so they are attributed like any edit.

### Roles during a session

The server re-checks access whenever it changes, and the change reaches open sockets
within 1 s (time-based expiry: within 1 s of the server's clock passing it; with the
test clock, before `POST /api/test/clock` returns):

| Event | Effect on open sockets |
|---|---|
| Role raised or lowered but still at least viewer (grant changed, edit link used) | `{"type":"role","role":"<role>","readonly":<bool>,"readonly_reason":<reason or null>}` |
| Access lost: grant removed, link revoked or expired, token covering removed, document deleted, owner disabled, admin deleted the content | close 4404 |
| Session ended (sign-out, idle or absolute expiry), token revoked or expired | close 4401 |
| Account disabled or deleted | close 4403 |
| Document becomes read-only for everyone (quota, size) or writable again | `role` with the reason |

An update that arrives after the server applied the change is judged with the new role.

### Close codes

The close reason is the code's name. "Reconnect" says what a client does next.

| Code | Name | When | Reconnect |
|---|---|---|---|
| 1000 | `normal` | The client closed | no |
| 1001 | `going_away` | Server shutting down or restarting | yes, with backoff |
| 1006 | (abnormal, no frame) | Network loss | yes, with backoff |
| 4400 | `invalid` | Malformed or out-of-order frame | no; a client bug |
| 4401 | `unauthenticated` | Session ended, token revoked or expired | no; sign in again |
| 4403 | `disabled` | Account disabled | no |
| 4404 | `not_found` | Access lost | no |
| 4408 | `timeout` | No `hello` within 10 s, or nothing received for 45 s | yes, with backoff |
| 4409 | `reset` or `peer` | After a `reject`; an unacceptable peer; `vv` older than the trim point | yes, at once, with a fresh replica (`vv` and `peer` null) |
| 4413 | `too_large` | A frame over its limit | no |
| 4426 | `protocol` | Unsupported `protocol` | no; reload the page |
| 4429 | `rate_limited` | A frame waited more than 10 s for the rate limit | yes, backoff of at least 5 s |
| 4503 | `busy` | The server cannot serve the document now | yes, backoff of at least 5 s |

Keepalive: the server sends a WebSocket ping every 20 s and closes 4408 a socket from
which nothing (frame or pong) arrived for 45 s. Because a browser cannot send pings,
the client sends `{"type":"ping","id":<n>}` when it has received nothing for 20 s; the
server answers `{"type":"pong","id":<n>}`. A client that has received nothing for 45 s
treats the socket as lost.

### Reconnect and the read-only grace period (A3, A11)

No offline mode. When a socket closes with a code marked "yes":

- The editor stays editable for `limits.grace_seconds` (10 s, A11) and keeps local
  changes. It reconnects at once, then after 1, 2, 4, 8, 16 and 30 s (30 s from then
  on), each delay varied by up to 20 percent either way; the schedule restarts after a
  `welcome`.
- If no `welcome` has arrived when the grace ends, the editor becomes read-only with a
  notice that it is reconnecting and how many changes are not yet saved. Unsent changes
  stay in memory only (never in browser storage). On `welcome` it sends them (step 4 of
  the handshake) and becomes editable again.
- Closing the tab while any update is unacknowledged asks the person to confirm.
- "Saved" is shown only when every local update has been acknowledged.
- On 4409 the editor reconnects at once with a fresh replica and reports the reset. On a
  "no" code it becomes read-only and says why (sign in again, access removed, reload).

### Whole-document saves alongside live sessions

The HTTP routes stay as they are; the CRDT is behind them.

- `GET /api/documents/{id}`, `GET /api/documents/{id}/meta`, the view-link document,
  account export and every other route that returns content or a `version` first seal
  the live state into a new version if any update was accepted since the latest
  version. The content returned is that version's text, and `ETag` its number. The
  document list (`GET /api/documents`) does not seal; it shows the latest sealed
  `version`, `updated_at` and `size`.
- `PUT /api/documents/{id}` with `If-Match` seals first, then compares: live edits since
  the client's version make it stale (409 `conflict` with `current_version`), exactly
  as for an HTTP save today. When it is current, the server imports the body, writes the
  difference between the live state and the imported document into the CRDT as one
  change under a fresh peer issued to the caller (elements matched by page key and id;
  an element whose passthrough differs is deleted and created again, since passthrough
  is write-once), logs and broadcasts it like any update, and seals a version of kind
  `save` whose text is the body as sent. Live clients see the save as a remote update. A
  body that would break V6 or V7 is refused with 413 `too_large`.
- A document created over HTTP, or saved before sync existed, has no CRDT state until
  it is first opened live or changed: the server then builds it from the latest
  version's text (`Replica::from_document` of the import, under a fresh peer issued as
  `import` to the document's owner), once, under the document's lock.
- `.drawio` stays authoritative. Every version has a text: the body as sent for
  `create` and `save`, the exporter's output (`diagrove_compat_drawio::export`, default
  options) of the live document at the moment of sealing for `auto`, `restore` and
  named versions. The latest version's text is what every HTTP reader and the account
  export get. Its import equals the live document at that moment, apart from elements
  whose id repeats an earlier element's id in the same text (kept as written, 03, and
  outside this rule; seventh amendment); byte equality with
  the export holds for `auto` and `restore` versions, and for a `save` whose body
  round-trips exactly (DC5).

The agent routes of 09 ("Agent API contract") are the exception: they read and write
the live state and do not seal.

### Persistence (closes CS2)

Tables (a new migration):

- `doc_states`: per document the latest snapshot (Loro bytes), the `log_seq` it
  includes, its version vector, whether history was trimmed and at which version
  vector, the schema.
- `doc_updates`: per document and `log_seq`, the update bytes, the peer, the user and
  token it is attributed to, the time received.
- `doc_peers`: per document and peer, the principal (user, token, anonymous never
  stored), how it was issued, when, and whether it is retired.
- `document_versions` gains `kind`, `name`, `restored_from`, `log_seq` (the state is
  every update up to it), `vv` and `authors` (see "Version history").

Rules:

- Durable before acknowledged: the log row is committed before the `ack` and the
  broadcast. A server killed at any moment loses no acknowledged update. The same
  holds for a refusal: the peer's retirement is committed before the `reject` is sent,
  so a peer that was told it is retired stays retired across a restart.
- Loading a document's live state: its snapshot, then its log rows after the snapshot's
  `log_seq` in order. A snapshot with an older schema is migrated (`migrate`, 03 DM4)
  by the server under the document's lock before any client sees it.
- Compaction: when the log after the snapshot reaches 1,000 rows or 8 MiB, or when the
  last socket on the document closes and the log is not empty, the server writes a new
  full snapshot (with history) and deletes the log rows it includes, in one
  transaction.
- History trim: when no socket has been open on the document for 10 minutes and the
  full snapshot is over 8 MiB and more than four times a shallow snapshot of the same
  state, the server replaces it with a shallow snapshot at the current frontiers
  (`Replica::shallow_snapshot`). A client that later presents an older `vv` is reset
  (4409). Old states stay reachable through versions, which keep their own text.
- One writer: a document's live state is held by one task in one server process,
  under a Postgres advisory lock on the document id. A process that cannot take the lock
  closes the socket 4503.

### Several server instances (closes CS3)

A single node serves sync (A10). Live state, sockets, presence and the per-document
order of updates are in one process; the per-document lock above stops a second process
from writing the same document but does not route its clients. Running several
instances for one database needs sticky routing by document and a fan-out between
nodes (Valkey pub/sub is the candidate, D28), which is not built. On shutdown (SIGTERM)
the server stops accepting sockets, finishes the updates it is processing, seals every
document with unsealed updates, closes sockets with 1001 and releases its locks, so a
replacement process (a redeploy) takes over within the clients' backoff.

### Images (M3-10)

Images stay content-addressed and outside the CRDT; a document refers to one as
`/api/images/<hash>` in a style value, as today. The set of images a document refers to,
which decides who may read an image, is:

- every image uploaded to it through `POST /api/documents/{id}/images`, added at
  upload so live peers can load it at once, and kept until the document is deleted,
  whether or not any version refers to it;
- every image a retained version's text refers to, under the rule below.

An image a version's text refers to joins the set when that version is stored (a
`save`, `create`, `restore` or a seal of live edits; not before, so an image named only
in unsealed live edits is not yet in the set), and only if one of the people who made
the change could read that image at that moment: through the set of another document
they can view, or because they uploaded it. A change made with a token counts as its
user's, within the token's documents. A reference that passes neither test adds
nothing, as does a hash the server does not hold; the reference stays in the text
(seventh amendment: knowing a hash does not grant the image).

The set is recomputed when versions are thinned or removed by the cap, and when the
document is deleted; an image no document's set holds any more is removed from storage.
For the owner's byte quota, each distinct image in the sets of a user's owned documents
counts once, whoever uploaded it. A save or a seal is never refused because of an image
it refers to; the quota is checked on uploads and on stored versions as before. Versions
stored before this rule existed are not scanned.

### Limits (M3-11, A14)

| Limit | Value | When exceeded |
|---|---|---|
| Binary frame from a client | 4 MiB | close 4413 |
| Text frame | 64 KiB | close 4413 |
| Update frames per socket | 30 per second, burst 120 | the server stops reading the socket until within the rate; a frame waiting more than 10 s closes 4429 |
| Update bytes per socket | 2 MiB per second, burst 8 MiB | as above |
| Presence messages per socket | 20 per second, burst 40 | excess dropped silently |
| Sockets per document | 50 | 503 `busy` at upgrade |
| Sockets per user or token | 20 | 503 `busy` at upgrade |
| New sockets | `DIAGROVE_RATE_SYNC`, default 60 per 60 s per user (per IP when anonymous) | 429 at upgrade |
| Elements per document, encoded state, text sizes | V6 and V7 | `reject` `too_large` |
| Sealed `.drawio` text | 10 MB, as a save | the document becomes read-only for everyone (`role`, `too_large`) until a restore or a save makes it smaller |
| Owner's byte quota | as 08 "Limits", counted on every stored version at each seal (DP-12 F1) | read-only for everyone (`quota_exceeded`) until under quota again, checked at each seal and each new socket |

## Presence

Ephemeral: never stored, never in the CRDT, not part of any version. Carried in text
frames on the sync socket.

- Identity comes from the server, never from the client: a participant is

```json
{"session":"<id>","kind":"person"|"agent","user":{"id":"<id>","name":"<name>"},
 "token":{"id":"<id>","name":"<name>"}|null,"colour":"#30638e","role":"editor",
 "presence":{"cursor":..,"selection":..,"viewport":..,"following":..}|null}
```

  `kind` is `agent` for a token connection, `person` otherwise. `colour` is one of
  `#d1495b`, `#edae49`, `#00798c`, `#30638e`, `#6a4c93`, `#2a9d8f`, `#e76f51`,
  `#8ab17d`, `#b5838d`, `#3d5a80`, `#9b5de5`, `#f15bb5`, chosen by the first byte of
  SHA-256 of the user id (the token id for an agent) modulo 12, so it is stable across
  sessions. Anonymous view-link sockets are not participants: they receive presence but
  are never listed and their `presence` messages are ignored (A17).
- The client sends `{"type":"presence", ...}` with any of the fields below; an absent
  field is unchanged, null clears it. Viewers and commenters may send presence.
  - `cursor`: `{"page":"<page key>","x":<number>,"y":<number>}`, page coordinates.
  - `selection`: `{"page":"<page key>","ids":["<element id>", ...]}`, at most 1,000 ids.
  - `viewport`: `{"page":"<page key>","x","y","width","height"}`, the visible area in
    page coordinates.
  - `following`: the `session` of a participant this one follows, or null.
  Numbers must be finite; strings at most 1 KiB; otherwise close 4400.
- The server sends others `{"type":"presence","session":"<id>","presence":{...}}` with
  the sender's whole current presence, at most 10 times a second per sender (the latest
  state wins; intermediate states may be dropped), and within 1 s of receiving it.
- `{"type":"join","participant":<participant>}` when a participant's socket is welcomed;
  `{"type":"leave","session":"<id>"}` when it closes (within 1 s, or 45 s for a socket
  that went silent). The new socket's own `welcome` lists everyone already there.
- Follow mode is the editor's: it shows the followed participant's `viewport`.

## Version history

### What a version is

A version is a sealed, numbered state of the document with its `.drawio` text. Numbers
are the HTTP `version` integers, increasing by 1 per version and never reused. Kinds:

| Kind | Made by | Text |
|---|---|---|
| `create` | `POST /api/documents` | the body as sent |
| `save` | `PUT /api/documents/{id}` | the body as sent |
| `restore` | the restore route | the export of the restored state |
| `auto` | sealing (A16): an HTTP read with unsealed updates; 10 minutes after the first unsealed update (a checkpoint); the last socket on the document closing; server shutdown | the export of the live state |

Naming (`POST .../versions`) seals the live state if needed and gives the latest
version a name; any kind can carry a name. A version records `authors`: every
principal whose changes it contains since the previous retained version, each as
`{"user":{"id","name"}|null,"token":{"id","name"}|null,"agent":<bool>}` (`user` null
when that account was deleted; `agent` true and `token` set for changes made with a
token, 09 "Tokens").

### Retention (A12)

Kept until the document is deleted: the latest version, `create`, `restore` and every
named version. Other versions are thinned by the hourly job: all from the last 24
hours; the latest of each hour for 7 days; the latest of each day for 90 days; the
latest of each week after that. A removed version's `authors` are merged into the next
retained version. Every stored version counts against the owner's byte quota, and
the per-document cap of "Limits" (`DIAGROVE_HISTORY_VERSIONS`) holds as well: when it
is reached, the oldest versions that this thinning would not keep for life go first
(amended 2026-12-21 by the security review, DP-12 F1; before, only the latest
version's size counted).

### Restore

Restoring version `v` writes, as one change under a fresh peer issued to the caller,
the difference between the live state and the import of `v`'s text (as a save does),
broadcasts it, and seals a new version of kind `restore` with `restored_from: v`.
Nothing is rewritten: `v` and every version after it stay as they were. A restore is
audited as `version_restored`.

### Who

Listing and reading versions: editor and up, by session or by a token covering the
document (A13). Naming and restoring: editor and up, by session or an `edit` token.
Viewers and commenters see only the current content.

## Security

- All input files are untrusted: XML parsing with entity expansion disabled,
  decompression size limits, image size limits, SVG served sandboxed and rendered
  without script or external fetches.
- Links in diagrams are never fetched by the server.
- Responses carry `Content-Security-Policy` (scripts from self only, `wasm-unsafe-eval`
  for the editor, `form-action 'self'`), `X-Content-Type-Options: nosniff`,
  `Referrer-Policy: no-referrer`, and `Strict-Transport-Security` when the public URL
  is HTTPS.
- Raw document text (a `.drawio` body may contain XHTML elements) is never rendered on
  the Diagrove origin: every response carrying it has the raw-content headers
  `Content-Disposition: attachment`, `X-Content-Type-Options: nosniff` and
  `Content-Security-Policy: default-src 'none'; sandbox` (DP-12 F3). Clients read it
  with `fetch`, which these headers do not affect.
- OAuth: PKCE, state and nonce as in "Identity"; `return_to` restricted to local paths;
  client secrets only in the environment.
- Agent tokens are stored hashed; a token never appears in logs or the audit table.
- Rate limits as in "Limits"; audit log as in "Audit".
- A security review is done before an instance with open signup is advertised.

## Open questions

- CS1: CRDT library: Loro, decided as DM1 (03-document-model).
- CS2: Closed 2026-12-21 by "Persistence" under "Sync protocol contract": full
  snapshots at 1,000 rows, 8 MiB or the last socket closing; shallow trim of idle,
  large histories.
- CS3: Closed 2026-12-21 for M3 by A10: one node serves sync, with a per-document lock
  as a guard; several nodes need routing by document and a fan-out, not built.
- CS4: Closed 2026-12-20 by D22 and "Identity": accounts link only on a verified
  matching email or an explicit link step.
- CS5: Transfer of document ownership, and what happens to documents shared with others
  when their owner leaves (now: deleted with the owner after 30 days).
- CS6: Privacy policy, terms and the provider consent screens for a public instance.
  For the owner's instance: pages in `crates/app/web/legal/` and the Google app
  published (2026-12-21); a legal review and the name check remain (R9).
