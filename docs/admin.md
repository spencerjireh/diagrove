# Administering Diagrove

This guide is for the person who runs a Diagrove instance day to day: managing
accounts, deciding who may sign up, understanding the limits, and finding out what
went wrong when something does. It assumes the server is installed as described in
[install.md](install.md).

Contents:

- [Who is an admin](#who-is-an-admin)
- [How admin actions are made](#how-admin-actions-are-made)
- [Users](#users)
- [Signup mode, allow list and public links](#signup-mode-allow-list-and-public-links)
- [Invites](#invites)
- [Blocked domains](#blocked-domains)
- [Quotas](#quotas)
- [Rate limits](#rate-limits)
- [Sharing, links and public access](#sharing-links-and-public-access)
- [Agent tokens, the agent API and MCP](#agent-tokens-the-agent-api-and-mcp)
- [The audit log](#the-audit-log)
- [Account export and deletion](#account-export-and-deletion)
- [The purge job](#the-purge-job)
- [Logs](#logs)
- [Troubleshooting](#troubleshooting)

Examples use `https://diagrams.example.com` as the public address and the default
database user and name, `diagrove`.

## Who is an admin

An account is an admin when its owner has signed in with an email listed in
`DIAGROVE_ADMIN_EMAILS` ([install.md](install.md#naming-the-admin)). That list is
the only way to become one.

An admin can:

- list and search accounts and see how much each stores;
- disable and re-enable an account, including bringing back an account its owner
  deleted within the last 30 days;
- delete every document an account owns;
- change who may sign up, and whether view links work for signed-out visitors;
- invite people by email;
- block whole email domains.

An admin cannot read other people's documents through these routes, cannot sign in
as someone else, and cannot change quotas or rate limits while the server runs
(those are settings, changed in `.env` and applied by a restart).

### Taking the admin right away

Removing an email from `DIAGROVE_ADMIN_EMAILS` stops it from *becoming* an admin
but does not change an account that already is one. To demote an account, first
remove the email from the list and restart the server, then clear the flag in the
database:

```bash
docker compose exec -T postgres psql -U diagrove -d diagrove -c "UPDATE users SET admin = false WHERE email = 'former.admin@example.com'"
```

The change applies to that person's next request.

## How admin actions are made

**There is no admin screen in the editor yet.** Admin actions are HTTP requests to
the server under `/api/admin/`, made with your own signed-in browser session. The
examples below use `curl`.

Every admin request needs two things from your session:

- the session cookie, `diagrove_session`, which proves who you are;
- for anything that changes something, the header `X-Diagrove-CSRF` with your
  session's CSRF value.

Agent tokens are refused on admin routes; only a browser session of an admin works.

To set up a terminal for the examples:

1. Sign in to your instance in a browser with your admin account.
2. Open the browser's developer tools, find the cookies stored for your site, and
   copy the value of the cookie named `diagrove_session`. Treat it like a
   password: whoever has it is signed in as you until you sign out.
3. In a terminal, set the address and read the cookie value without echoing it or
   leaving it in your shell history:

   ```bash
   BASE=https://diagrams.example.com
   ```

   ```bash
   read -rs SESSION
   ```

4. Fetch your CSRF value and check that the server sees you as an admin. The
   second command should print `True`:

   ```bash
   CSRF=$(curl -fsS -H "Cookie: diagrove_session=$SESSION" "$BASE/api/me" | python3 -c 'import json,sys; print(json.load(sys.stdin)["csrf"])')
   ```

   ```bash
   curl -fsS -H "Cookie: diagrove_session=$SESSION" "$BASE/api/me" | python3 -c 'import json,sys; print(json.load(sys.stdin)["admin"])'
   ```

Answers are JSON. An error has the form `{"error":"<code>","message":"<text>"}`:
`unauthenticated` (401) means the cookie is wrong or the session has ended,
`forbidden` (403) with "admins only" means the account is not an admin, and `csrf`
(403) means the `X-Diagrove-CSRF` header is missing or wrong.

Every admin change is written to the [audit log](#the-audit-log) with your account
and address.

## Users

List accounts, newest first (at most 500 per request):

```bash
curl -fsS -H "Cookie: diagrove_session=$SESSION" "$BASE/api/admin/users"
```

Search by part of an email or name:

```bash
curl -fsS -H "Cookie: diagrove_session=$SESSION" "$BASE/api/admin/users?q=example.org"
```

Each entry has the account's `id` (used in the commands below), `email`, `name`,
whether it is an `admin`, whether it is `disabled`, `deleted_at` (set when the
owner deleted the account), `created_at`, and `usage` with the number of documents
it owns and the bytes it stores.

### Disabling and re-enabling an account

```bash
curl -fsS -X POST -H "Cookie: diagrove_session=$SESSION" -H "X-Diagrove-CSRF: $CSRF" "$BASE/api/admin/users/<id>/disable"
```

A disabled account is locked out at once: its sessions end, its agent tokens are
refused, and it cannot sign in again. The documents it owns are kept but become
unreachable for everyone: people they were shared with no longer see them and
their links stop working. Nothing is deleted.

```bash
curl -fsS -X POST -H "Cookie: diagrove_session=$SESSION" -H "X-Diagrove-CSRF: $CSRF" "$BASE/api/admin/users/<id>/enable"
```

Enabling reverses all of that. It also restores an account whose owner deleted it,
as long as the 30 days before its documents are purged have not passed
([Account export and deletion](#account-export-and-deletion)).

Both answer with status 204 and no body.

### Deleting an account's content

```bash
curl -fsS -X DELETE -H "Cookie: diagrove_session=$SESSION" -H "X-Diagrove-CSRF: $CSRF" "$BASE/api/admin/users/<id>/content"
```

This deletes every document the account owns, with their history, sharing and
links, and the images no other document uses. **It takes effect immediately and
cannot be undone** except from a backup. The account itself stays and can keep
being used; disable it as well if that is what you want. Documents that others own
and shared with this account are untouched.

There is no route that removes an account row itself. A disabled or deleted
account keeps its row (email, name, sign-in identities) in the database.

## Signup mode, allow list and public links

The three instance settings an admin can change while the server runs are the
signup mode, the allow list, and whether view links work for signed-out visitors.
See what is in effect:

```bash
curl -fsS -H "Cookie: diagrove_session=$SESSION" "$BASE/api/admin/settings"
```

```json
{"public_links":true,"signup":"invite","signup_allow":[]}
```

Change any of them by sending only the members you want to change. `signup` is
`open`, `invite` or `allowlist` ([what the modes mean](install.md#who-may-create-an-account));
`signup_allow` is a list of emails and `@domain` entries and replaces the whole
list; `public_links` is `true` or `false`:

```bash
curl -fsS -X PUT -H "Cookie: diagrove_session=$SESSION" -H "X-Diagrove-CSRF: $CSRF" -d '{"signup":"allowlist","signup_allow":["@example.com"]}' "$BASE/api/admin/settings"
```

The answer shows the settings now in effect. They apply from the next sign-in or
link visit; no restart is needed.

**A value changed this way is stored in the database and from then on wins over
`DIAGROVE_SIGNUP`, `DIAGROVE_SIGNUP_ALLOW` or `DIAGROVE_PUBLIC_LINKS` in `.env`.**
Editing `.env` afterwards has no effect on that setting. To see what is stored,
and to hand a setting back to `.env`, use the database:

```bash
docker compose exec -T postgres psql -U diagrove -d diagrove -c "SELECT key, value FROM settings"
```

```bash
docker compose exec -T postgres psql -U diagrove -d diagrove -c "DELETE FROM settings WHERE key = 'signup'"
```

The keys are `signup`, `signup_allow` and `public_links`.

## Invites

In `invite` and `allowlist` mode, an invite lets one email address create an
account. Diagrove sends no email: tell the person yourself that they can now sign
in.

```bash
curl -fsS -X POST -H "Cookie: diagrove_session=$SESSION" -H "X-Diagrove-CSRF: $CSRF" -d '{"email":"new.person@example.com"}' "$BASE/api/admin/invites"
```

List invites (each shows `used_at` once the person has signed up), and withdraw
one by its `id`:

```bash
curl -fsS -H "Cookie: diagrove_session=$SESSION" "$BASE/api/admin/invites"
```

```bash
curl -fsS -X DELETE -H "Cookie: diagrove_session=$SESSION" -H "X-Diagrove-CSRF: $CSRF" "$BASE/api/admin/invites/<id>"
```

The person must sign in with exactly the invited address, as their provider
reports it. Besides invites, sharing a document with an email address also lets
that address sign up in these modes.

## Blocked domains

Blocking a domain refuses sign-up and sign-in for every email on it, in every
signup mode, and **disables the accounts that already exist on it**.

```bash
curl -fsS -X POST -H "Cookie: diagrove_session=$SESSION" -H "X-Diagrove-CSRF: $CSRF" -d '{"domain":"spam.example"}' "$BASE/api/admin/blocked-domains"
```

```bash
curl -fsS -H "Cookie: diagrove_session=$SESSION" "$BASE/api/admin/blocked-domains"
```

```bash
curl -fsS -X DELETE -H "Cookie: diagrove_session=$SESSION" -H "X-Diagrove-CSRF: $CSRF" "$BASE/api/admin/blocked-domains/spam.example"
```

The match is on the exact domain after the `@`; subdomains are separate domains.
Unblocking a domain does **not** re-enable the accounts that blocking disabled;
enable those one by one ([Users](#users)). Blocked domains exist only in the
database; there is no setting for them.

## Quotas

Two limits apply to every account alike. They are settings
([install.md](install.md#settings)), changed in `.env` and applied by restarting
the server; there is no per-account quota.

| Setting | Default | What counts |
|---|---|---|
| `DIAGROVE_QUOTA_DOCUMENTS` | 200 | Documents the account owns |
| `DIAGROVE_QUOTA_BYTES` | 524288000 (500 MB) | The text of every kept version of every document the account owns (history included, not only the current version), plus the images in them |

Related limits:

- `DIAGROVE_HISTORY_VERSIONS` (default 100) caps the versions kept per document.
  Within that cap the server thins old versions by itself every hour: it keeps
  everything from the last 24 hours, then the last version of each hour for 7
  days, of each day for 90 days, and of each week after that. The first version,
  named versions and restores are always kept.
- A single document may be at most 10 MB as a `.drawio` file, and a single image
  at most 10 MB. These two are fixed.

When a save, upload or new document would go over a quota, the server refuses it
with status 413 and the code `quota_exceeded`, and changes nothing. The editor
tells the person they have reached their storage limit. Content shared *with* a
person counts against its owner, not against them.

Lowering a quota below what someone already uses deletes nothing; it only stops
them from adding more until they delete documents. An admin sees each account's
usage in the [user list](#users).

## Rate limits

Rate limits protect the server from a runaway script or an abusive client. Each is
a number of requests per window of seconds. A request over the limit gets status
429, the code `rate_limited`, and a `Retry-After` header with the seconds to wait.

| Bucket | Default | Counted per | What it limits |
|---|---|---|---|
| `IP` | 1200/60 | client address | Every request to `/api/`, `/auth/` and `/mcp` |
| `AUTH_START` | 30/60 | client address | Starting a sign-in |
| `AUTH_CALLBACK` | 30/60 | client address | Returning from the sign-in provider |
| `CREATE` | 60/3600 | account | Creating documents |
| `SAVE` | 600/3600 | account | Whole-document saves, renames, and batches of edits made by agents |
| `UPLOAD` | 120/3600 | account | Image uploads |
| `SHARE` | 120/3600 | account | Changes to sharing, links and tokens |
| `EXPORT` | 3/3600 | account | Account exports |
| `TOKEN` | 600/60 | agent token | Every request made with that token |
| `SYNC` | 60/60 | account, or client address when signed out | Opening live-editing connections |

To change one, set `DIAGROVE_RATE_<BUCKET>` to `<count>/<seconds>` and restart.
`DIAGROVE_RATE_AUTH` sets both sign-in buckets at once. The compose file does not
pass these variables by default;
[install.md](install.md#settings-the-compose-file-does-not-pass) shows how to add
them. There is no switch to turn a limit off; set a high count instead.

Things to know:

- "Client address" is the IPv4 address, or for IPv6 the client's /64 network.
  Behind a reverse proxy it is only right if `DIAGROVE_TRUSTED_PROXIES` is set
  ([install.md](install.md#trusted-proxies-and-the-client-address)); otherwise
  all visitors share the proxy's address and one `IP` budget.
- Work done with an agent token counts both in that token's `TOKEN` bucket and in
  its owner's `CREATE`, `SAVE` and `UPLOAD` buckets, so several tokens of one
  person share that person's limits.
- Live editing is not counted in `SAVE`: changes travel over the WebSocket, which
  has its own limits per connection. A document accepts at most 50 live
  connections at a time and one person or token at most 20; beyond that a new
  connection is refused with status 503 and the code `busy`.
- Counters live in memory or in Valkey
  ([install.md](install.md#rate-limit-counters)). In memory they reset when the
  server restarts.

## Sharing, links and public access

What people can do without an admin, so you know what your instance exposes:

- **Sharing with people.** A document's owner can give other people access by
  email, as editor, commenter or viewer. If no account has that email yet, the
  share waits and takes effect when the person first signs in with it. In `invite`
  and `allowlist` mode, such a pending share also allows that person to sign up.
- **View links.** The owner can create a link of the form
  `https://diagrams.example.com/s/<long random id>` that opens the document
  read-only **for anyone who has the link, without signing in**. Links can have an
  expiry and can be revoked by the owner.
- **Edit links.** A link that gives edit access always requires signing in first;
  the person who follows it is then added to the document as an editor. Under
  `invite` mode, a stranger with an edit link still cannot create an account.

`DIAGROVE_PUBLIC_LINKS` (or the `public_links` setting an admin changes, see
[above](#signup-mode-allow-list-and-public-links)) decides whether view links work
for signed-out visitors. With it set to `false`, a view link shows the document
only to people who are signed in to your instance; for a signed-out visitor the
server refuses to hand out the document. This is the setting to turn off if
nothing on your instance should be readable without an account.

Link ids are kept out of the server's request log (they are written as `{link}`),
and the audit log records only the first six characters of a link's id.

Links to documents stop working while their owner's account is disabled, and for
good when the document is deleted.

## Agent tokens, the agent API and MCP

Programs and AI agents work on documents through the same server, with **agent
tokens**. Nothing needs to be switched on, and there is no setting that switches
it off.

- **Who creates tokens.** Any signed-in person, for themselves, in the editor
  under "Access tokens". A token is shown once when created and starts with
  `dgv_`. The server stores only a hash of it.
- **What a token can do.** A token has a scope, read or read-and-edit, and covers
  either all of its owner's documents or a chosen list. It can never do more than
  its owner can, and it can never manage sharing, links, tokens or the account,
  and never use admin routes.
- **How it is used.** As an HTTP header, `Authorization: Bearer <token>`, on the
  document routes under `/api/documents/`. The routes for reading pages and
  elements, rendering a page as an image, applying a batch of edits and exporting
  are described in [09-agent-api](specs/09-agent-api.md).
- **MCP.** The server also offers these as tools to MCP clients at
  `https://diagrams.example.com/mcp` (streamable HTTP, protocol revision
  `2025-06-18`), with the same bearer token. The endpoint keeps no session and
  answers each `POST` with one JSON response, so it needs no special proxy
  support. It accepts only bearer tokens, never the browser session. Its tools are
  `list_documents`, `create_document`, `list_pages`, `read_outline`,
  `read_elements`, `view_page`, `apply_operations` and `export_document`.
- **Sizes.** A batch of edits may be up to 4 MiB as a request body, and a request
  to `/mcp` up to 5 MiB. A reverse proxy must allow that.
- **What others see.** Edits made with a token show up live for people who have
  the document open, with the token listed as an agent, and appear in the
  document's version history under the token's name.
- **Stopping one.** The owner revokes a token in the same place it was created.
  Disabling an account stops all of its tokens at once. There is no admin route
  that lists or revokes another person's tokens.
- **Tracing.** The audit log records `token_created`, `token_revoked`, and
  `token_used` for the first use of each token on each day, with the client
  address; writes made with a token are recorded with the token as the actor.

A quick check that a token works, which lists the pages of a document the token
covers:

```bash
curl -fsS -H "Authorization: Bearer $TOKEN" "$BASE/api/documents/<document id>/pages"
```

## The audit log

The server keeps an append-only record of security-relevant events in the
`audit_log` table of the database: sign-ins and refused sign-ins (with the
reason), sign-outs, signups refused, accounts linked, disabled, enabled and
deleted, sharing and link changes, token creation, first daily use and
revocation, document creation, saves, renames and deletions, image uploads,
account exports, version restores, invites, and every admin action.

There is no route or screen for reading it. Read it with SQL. The newest 50
events:

```bash
docker compose exec -T postgres psql -U diagrove -d diagrove -c "SELECT id, at, actor_kind, actor_id, ip, action, target, detail FROM audit_log ORDER BY id DESC LIMIT 50"
```

Each row has a sequence number (`id`), the time (`at`, in UTC), who acted
(`actor_kind` is `user`, `token` or `anonymous`, and `actor_id` is the account or
token id), the client address (`ip`), the `action`, the `target` (an account,
document, token, invite or domain) and a JSON `detail`.

Everything one account did, by its email:

```bash
docker compose exec -T postgres psql -U diagrove -d diagrove -c "SELECT a.at, a.ip, a.action, a.target, a.detail FROM audit_log a JOIN users u ON u.id = a.actor_id WHERE u.email = 'someone@example.com' ORDER BY a.id DESC LIMIT 100"
```

Refused sign-ins and signups in the last day, with the reason:

```bash
docker compose exec -T postgres psql -U diagrove -d diagrove -c "SELECT at, ip, action, detail FROM audit_log WHERE action IN ('sign_in_failed', 'signup_refused') AND at > now() - interval '1 day' ORDER BY id DESC"
```

Rows are kept for one year; the [purge job](#the-purge-job) deletes older ones.
The log is part of the database, so it is backed up and restored with it.
Document contents are never written to it.

## Account export and deletion

Both are done by each person for their own account, in the editor under
"Account". They matter to you because of what they do to stored data.

- **Export.** "Download export" produces one zip with every document the person
  owns as a `.drawio` file, the images in them, and a `manifest.json`. It is
  limited to 3 exports an hour per account (`DIAGROVE_RATE_EXPORT`). Documents
  that others shared with the person are not included.
- **Deletion.** The person confirms by typing their email. The account is closed
  at once: they are signed out, their tokens and links stop working, and the
  documents they own become unreachable for everyone, exactly as when an admin
  disables the account. **Thirty days later** the purge job deletes those
  documents and the account's tokens for good.

During the 30 days an admin can bring the account back, with everything in it, by
enabling it ([Users](#users)). The person cannot do this themselves, because a
deleted account cannot sign in. After the purge, enabling the account still lets
the person sign in again, but to an empty account.

The account's row (email, name, linked sign-in identities) stays in the database
after the purge; only its documents, their images and its tokens are removed.

A person can also delete single documents. That is immediate and final: there is
no bin and no grace period, and only a backup brings such a document back.

## The purge job

The server runs a clean-up job by itself when it starts and then every hour.
Nothing needs to be scheduled. It:

- deletes the documents and tokens of accounts deleted more than 30 days ago;
- removes stored images that no document uses any more;
- deletes sign-in sessions older than 30 days (a session also ends after 14 days
  without use);
- deletes audit rows older than one year;
- thins version history as described under [Quotas](#quotas).

Each run writes one log line with what it removed:

```text
INFO diagrove_server: purge r=PurgeReport { documents: 0, images: 0, sessions: 0, audit_rows: 0 }
```

A failed run is logged as `purge failed` and tried again the next hour. The
30 days, 14 days and one year are fixed; there are no settings for them.

## Logs

The server writes its log to standard output, which Docker keeps:

```bash
docker compose logs -f diagrove
```

```bash
docker compose logs --since 1h diagrove
```

What is in it:

- At start: a `starting` line with the settings in effect (secrets are left out),
  a `storage` line saying where images and rate-limit counters are kept, and a
  `listening` line.
- One `request` line for every request to `/api/`, `/auth/` and `/mcp`, for every
  request that changes something, and for every server error, with the method,
  the path, the status and the time taken. Query strings are never logged, and
  link ids in paths are replaced by `{link}`. Plain page and file downloads are
  not logged.
- `WARN` and `ERROR` lines for things that need attention, for example
  `sign-in callback failed` (with the provider's answer), `storage error`, or
  `purge failed`.

`DIAGROVE_LOG` sets the level (`info` by default; `debug` is much more verbose).
Client addresses are not in the request log; they are in the
[audit log](#the-audit-log).

The logs of the other services are read the same way, for example
`docker compose logs postgres`.

## Troubleshooting

Start with three commands: are the services up, does the server reach its
database, and what does it say?

```bash
docker compose ps
```

```bash
curl -sS -i http://localhost:8080/healthz
```

```bash
docker compose logs --since 15m diagrove
```

### The server keeps restarting

`docker compose ps` shows `Restarting` for `diagrove`. The last lines of its log
say why:

- `configuration error: <setting> ...`: a setting is missing or wrong. Fix it in
  `.env` and run `docker compose up -d` again
  ([what the server checks](install.md#what-a-bad-value-does)).
- `storage error: ...`: the server could not connect to Postgres or could not
  apply migrations. If the message mentions a migration that "was previously
  applied but is missing", you are starting an older version of Diagrove against a
  database that a newer version has changed; see
  [upgrade.md](upgrade.md#rollback).
- `cannot listen on ...`: the address in `DIAGROVE_LISTEN` is taken or invalid.

### The database is down

Signs: `/healthz` answers `503 database unavailable`, the editor loads but
nothing can be opened or saved, API requests answer with status 500 and the code
`internal`, and the log has `storage error` lines.

1. Look at Postgres: `docker compose ps postgres` and
   `docker compose logs --since 15m postgres`. Common causes are a full disk, the
   container having been stopped, or the host running out of memory.
2. Start it if it is stopped: `docker compose up -d postgres`.
3. The server reconnects by itself once Postgres answers; it does not need a
   restart. `/healthz` returns to `ok`.

### Sign-in fails: the callback URL does not match

Signs: after choosing a provider, the provider itself shows an error about the
redirect URI or callback URL and never returns to Diagrove; or Diagrove shows
"Sign-in refused".

The callback the server sends is always
`<DIAGROVE_PUBLIC_URL>/auth/<provider id>/callback`. Print exactly what your
server sends (the `redirect_uri` part of the output) and compare it, character by
character, with what is registered at the provider:

```bash
curl -s -o /dev/null -w '%{redirect_url}\n' https://diagrams.example.com/auth/github/start
```

Usual causes: `DIAGROVE_PUBLIC_URL` says `http` while the site is served over
`https`, or has a different host (`www.` or not) or port; the provider has the
callback of another instance; a trailing slash.

When Diagrove refuses a sign-in, the address of the refusal page ends in
`?reason=<code>`, and the same code is in the audit log
([refused sign-ins](#the-audit-log)):

| Reason | Meaning | What to do |
|---|---|---|
| `state_invalid` | The browser did not bring back the short-lived cookie set when sign-in started, or the attempt took over 10 minutes, or the callback page was loaded twice | The site must be reached over HTTPS at exactly `DIAGROVE_PUBLIC_URL`, start to finish; a sign-in started on another host name or over plain HTTP loses the cookie. Then try again |
| `provider_error` | The provider reported an error, or the server could not complete the exchange with it | Read the `sign-in callback failed` line in the server log: it carries the cause, such as a wrong client secret, an unreachable provider, or an issuer that does not match its discovery document |
| `email_unverified` | The provider did not say the person's email is verified | The person verifies their email at the provider (on GitHub, the primary email). For an OIDC provider, make it send `email_verified` |
| `signup_closed` | The person has no account and the signup mode does not admit them | Invite them, add them to the allow list, or change the mode ([Invites](#invites)) |
| `domain_blocked` | Their email's domain is blocked | [Blocked domains](#blocked-domains) |
| `disabled` | The account is disabled or was deleted by its owner | Enable it ([Users](#users)) |
| `identity_in_use` | While linking a second sign-in method: that identity or its email already belongs to another account | Sign in with that method directly instead |

If starting a sign-in answers with status 502 and the code `provider_error`, the
server could not reach the provider (for OIDC, its discovery document): check
outbound HTTPS from the container and the issuer URL.

### Live editing does not work: WebSocket blocked by a proxy

Signs: a document opens, but two people who have it open do not see each other's
changes or each other's presence.

Live editing needs a WebSocket connection to `/api/documents/<id>/sync`. Look at
the `request` lines for paths ending in `/sync` in the server log while someone
opens a document:

| What the log shows | Meaning |
|---|---|
| `status=101` | The connection was accepted; the proxy is not the problem |
| `status=400` | The request arrived without WebSocket upgrade headers: the proxy does not pass `Upgrade` and `Connection` |
| `status=403` | The `Origin` header is missing or is not `DIAGROVE_PUBLIC_URL`: the proxy rewrites it, or people use a different address than the configured one |
| `status=429` or `status=503` | A rate limit or the connection cap was hit ([Rate limits](#rate-limits)) |
| no `/sync` line at all | The request never reached the server: the proxy or something before it (a firewall, a CDN with WebSockets turned off) dropped it |

[install.md](install.md#what-the-server-needs-from-the-proxy) lists what the proxy
must pass and has a one-line test you can run from any computer. If connections
are accepted but drop after a fixed time, raise the proxy's idle or read timeout
above 60 seconds.

### A person cannot save: quota reached

Signs: the editor says the storage limit has been reached; saves, new documents or
image uploads fail; the `request` lines show `status=413`.

Find the account's usage in the [user list](#users) and compare it with the
quotas. Remember that the byte quota counts version history. The person can free
space by deleting documents they own. To give everyone more room, raise
`DIAGROVE_QUOTA_BYTES` or `DIAGROVE_QUOTA_DOCUMENTS`, or lower
`DIAGROVE_HISTORY_VERSIONS`, and restart.

A 413 with the code `too_large` instead of `quota_exceeded` means a single
document or image is over 10 MB, which no setting changes. If uploads of a few
megabytes fail before reaching the server (no `request` line), the reverse proxy's
body size limit is too low.

### Requests are refused with status 429

Someone hit a [rate limit](#rate-limits). If many unrelated people are affected
at once, the server is probably seeing them all as one address: set
`DIAGROVE_TRUSTED_PROXIES`
([install.md](install.md#trusted-proxies-and-the-client-address)).

### Saving is refused with status 403 and the code `csrf`

The browser's `Origin` does not equal `DIAGROVE_PUBLIC_URL`. People are using an
address other than the configured one (a second domain, an IP address, `http`
instead of `https`), or a proxy rewrites the header. Serve the site at one address
and set `DIAGROVE_PUBLIC_URL` to it.

### Images do not load or upload

Image requests answer with status 500 while everything else works: the image
storage is unreachable. With the bundled SeaweedFS, check
`docker compose ps seaweedfs` and its log. `/healthz` does not cover image
storage.

### Getting more detail

Set `DIAGROVE_LOG=debug` in `.env`, run `docker compose up -d`, reproduce the
problem, and set it back afterwards. When you report a problem, include the output
of `/version.json` and the relevant log lines; check them for addresses and names
you do not want to share.
