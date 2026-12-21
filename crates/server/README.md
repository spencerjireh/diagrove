# diagrove-server

The Diagrove server: one binary that serves the editor at `/` and the viewer at
`/viewer/`, sign-in under `/auth/`, the HTTP API under `/api/`, and share links under
`/s/`. The contract it implements is
[08-collaboration-and-server.md](../../docs/specs/08-collaboration-and-server.md);
storage is in [`crates/store`](../store) with migrations in [`migrations/`](../../migrations).

## Run it locally

You need Docker (for Postgres) and the Rust toolchain.

1. Start Postgres 17:

   ```bash
   docker run -d --name diagrove-pg -e POSTGRES_USER=diagrove -e POSTGRES_PASSWORD=diagrove-dev -p 127.0.0.1:55432:5432 postgres:17
   ```

2. Start the fake sign-in provider in another terminal. It approves every sign-in
   immediately (development only, see `examples/fake_provider.rs`):

   ```bash
   cargo run -p diagrove-server --example fake_provider
   ```

3. Optionally build the editor and viewer (`scripts/build-app.sh`, `scripts/build-web.sh`)
   and put them in one directory, editor at the top and viewer under `viewer/`:

   ```bash
   mkdir -p site/viewer && cp -R dist-editor/. site/ && cp -R dist/. site/viewer/
   ```

   Without this the API works and `/` answers 404.

4. Start the server:

   ```bash
   DIAGROVE_PUBLIC_URL=http://localhost:8080 \
   DIAGROVE_LISTEN=127.0.0.1:8080 \
   DIAGROVE_DATABASE_URL=postgres://diagrove:diagrove-dev@127.0.0.1:55432/postgres \
   DIAGROVE_DATA_DIR=./data \
   DIAGROVE_STATIC_DIR=./site \
   DIAGROVE_SESSION_SECRET="$(openssl rand -base64 32)" \
   DIAGROVE_SIGNUP=open \
   DIAGROVE_ADMIN_EMAILS=dev@example.com \
   DIAGROVE_PROVIDERS=dev \
   DIAGROVE_PROVIDER_DEV_KIND=oidc \
   DIAGROVE_PROVIDER_DEV_ISSUER=http://127.0.0.1:9010 \
   DIAGROVE_PROVIDER_DEV_CLIENT_ID=diagrove-local \
   DIAGROVE_PROVIDER_DEV_CLIENT_SECRET=unused-locally \
   DIAGROVE_PROVIDER_DEV_NAME="Dev sign-in" \
   DIAGROVE_TEST_CLOCK=1 \
   cargo run -p diagrove-server
   ```

   Migrations are applied at start. `/healthz` answers `ok` once the database does.

5. Sign in from a browser at <http://localhost:8080/auth/dev/start?return_to=/>, or with
   curl. The cookie jar keeps the session (the cookie is `Secure`; curl sends it to
   `localhost` over plain HTTP). Add `&email=...` to the provider URL to sign in as
   someone else:

   ```bash
   loc=$(curl -s -c jar -b jar -o /dev/null -w '%{redirect_url}' 'http://localhost:8080/auth/dev/start?return_to=/')
   cb=$(curl -s -o /dev/null -w '%{redirect_url}' "$loc&email=dev@example.com")
   curl -s -c jar -b jar -o /dev/null -w '%{http_code}\n' "$cb"
   csrf=$(curl -s -b jar http://localhost:8080/api/me | python3 -c 'import json,sys; print(json.load(sys.stdin)["csrf"])')
   curl -s -b jar -H "X-Diagrove-CSRF: $csrf" -H 'X-Diagrove-Title: First' --data-binary '<mxfile><diagram/></mxfile>' http://localhost:8080/api/documents
   ```

## Configuration

Every key of 08 "Server" (`DIAGROVE_PUBLIC_URL`, `DIAGROVE_DATABASE_URL`, `DIAGROVE_DATA_DIR`,
`DIAGROVE_STATIC_DIR`, `DIAGROVE_SESSION_SECRET`, `DIAGROVE_ADMIN_EMAILS`, `DIAGROVE_SIGNUP`,
`DIAGROVE_SIGNUP_ALLOW`, `DIAGROVE_PUBLIC_LINKS`, `DIAGROVE_PROVIDERS`,
`DIAGROVE_PROVIDER_<ID>_*`, `DIAGROVE_QUOTA_DOCUMENTS`, `DIAGROVE_QUOTA_BYTES`,
`DIAGROVE_TRUSTED_PROXIES`, `DIAGROVE_PROVIDER_<ID>_AUTH_URL` and `_API_URL`,
`DIAGROVE_RATE_<BUCKET>`, `DIAGROVE_TEST_CLOCK`, `DIAGROVE_S3_*`, `DIAGROVE_REDIS_URL`,
`DIAGROVE_HISTORY_VERSIONS`).
Details of the newer keys, and the first three, which 08 does not name:

| Key | Default | Meaning |
|---|---|---|
| `DIAGROVE_LISTEN` | `0.0.0.0:8080` | Address and port to listen on |
| `DIAGROVE_CONFIG_FILE` | none | A file of `KEY=value` lines; the environment wins over it |
| `DIAGROVE_LOG` | `info` | Log filter (`tracing` syntax) |
| `DIAGROVE_PROVIDER_<ID>_AUTH_URL` | `https://github.com` | GitHub providers only: base of `/login/oauth/authorize` and `/login/oauth/access_token` |
| `DIAGROVE_PROVIDER_<ID>_API_URL` | `https://api.github.com` | GitHub providers only: base of `/user` and `/user/emails` |
| `DIAGROVE_HISTORY_VERSIONS` | `100` | Most versions stored per document, at least 2: version 1 and the newest others. Every stored version counts against `DIAGROVE_QUOTA_BYTES` |
| `DIAGROVE_RATE_<BUCKET>` | see below | Rate limit as `<count>/<seconds>`; `DIAGROVE_RATE_AUTH` sets both sign-in buckets |
| `DIAGROVE_TEST_CLOCK` | off | `1` enables the test routes below; refused unless the public URL's host is `localhost`, `127.0.0.1` or `[::1]` |
| `DIAGROVE_S3_ENDPOINT` | none | S3-compatible endpoint for images, `http://` or `https://`, path-style (`http://seaweedfs:8333` in the compose stack). Unset or empty: images on disk under `DIAGROVE_DATA_DIR/images` |
| `DIAGROVE_S3_BUCKET` | none | Required with an endpoint. The bucket must exist |
| `DIAGROVE_S3_REGION` | `us-east-1` | Region used in the request signature |
| `DIAGROVE_S3_ACCESS_KEY`, `DIAGROVE_S3_SECRET_KEY` | none | Required with an endpoint. Never logged |
| `DIAGROVE_REDIS_URL` | none | `redis://[:password@]host[:port][/db]` of Valkey or Redis for rate-limit counters. Unset or empty: counters in memory. TLS (`rediss://`) is not supported |

`DIAGROVE_SIGNUP` defaults to `invite`. `DIAGROVE_STATIC_DIR` defaults to `static`. An
OIDC issuer must be `https`, except on `localhost`, `127.0.0.1` or `[::1]`.

Rate-limit buckets and defaults (fixed windows; 429 with `Retry-After` when exceeded;
counters in memory, or in Valkey with `DIAGROVE_REDIS_URL`, see below). "Client IP"
means the IPv4 address, or for IPv6 the client's /64, so a host cannot rotate through
its prefix to step around a limit. In memory, counters past 100,000 keys are trimmed
by dropping only windows that have ended:

| Bucket | Default | Counted per | What |
|---|---|---|---|
| `AUTH_START` (or `AUTH`) | 30/60 | client IP | `GET /auth/{p}/start`, `POST /auth/{p}/link/start` |
| `AUTH_CALLBACK` (or `AUTH`) | 30/60 | client IP | `GET /auth/{p}/callback` |
| `CREATE` | 60/3600 | user | `POST /api/documents` |
| `SAVE` | 600/3600 | user | `PUT` and `PATCH /api/documents/{id}` |
| `UPLOAD` | 120/3600 | user | `POST /api/documents/{id}/images` |
| `SHARE` | 120/3600 | user | grant, link and token changes |
| `EXPORT` | 3/3600 | user | `POST /api/me/export` (the zip is streamed, one document or image in memory at a time) |
| `TOKEN` | 600/60 | agent token | every request made with that token; creation, saves and uploads by token also count in the user's `CREATE`, `SAVE` and `UPLOAD` buckets |
| `IP` | 1200/60 | client IP | every `/api/` and `/auth/` request |

## Images in S3

With `DIAGROVE_S3_ENDPOINT` set, images are objects `images/<sha256>` in the bucket,
reached with path-style requests signed with AWS Signature Version 4; only `PUT`, `GET`,
`HEAD` and `DELETE` of single objects are used, so any S3-compatible store works
(SeaweedFS in the compose stack). Uploads check with `HEAD` first and skip content the
bucket already holds. Images written to disk before S3 was configured keep working:
an image missing from the bucket is read from `DIAGROVE_DATA_DIR/images`, copied to the
bucket and then removed from disk; removing an image removes both copies. When the
bucket cannot be reached, image uploads and reads answer 500 and everything else
works. `/healthz` checks only the database.

## Rate-limit counters in Valkey

With `DIAGROVE_REDIS_URL` set, each request is counted in Valkey with one script call
(`INCR` of `diagrove:rl:<bucket>:<window start>:<key>`, expiring with the window), so
limits are shared by every server using that Valkey and survive restarts. The server
connects on first use, so it starts even while Valkey is down.

On a Valkey outage the server fails open to its own memory: a request that cannot be
counted in Valkey within 250 ms (connecting included) is counted in this server's
in-memory counters instead and is never refused because of the outage. After a
failure the server leaves Valkey alone for 5 seconds, so requests do not each wait
for the timeout, then tries again; while Valkey is down a warning is logged at most
once a minute. Limits keep holding per server during an outage, at the price that
several servers each allow the full limit and that counts made in memory are not
carried back to Valkey. The alternative, refusing requests while counters are
unavailable, would turn a cache outage into a full outage of the API and sign-in.

## Client address and Cloudflare

The client IP (per-IP rate limits, audit rows, session rows) is the peer address,
unless the peer is in `DIAGROVE_TRUSTED_PROXIES`. Then `X-Forwarded-For` is read from
the right, skipping trusted proxies, and the first address that is not one is the
client.

`DIAGROVE_TRUSTED_PROXIES` is a comma-separated list of addresses and CIDR ranges, plus
the entry `cloudflare`, which adds Cloudflare's published edge ranges
(<https://www.cloudflare.com/ips-v4> and `ips-v6`, copied into `config.rs` as
`CLOUDFLARE_RANGES`; update them there when Cloudflare changes the list). When the
last trusted hop of that walk, or the peer itself, is a Cloudflare address, the client
is taken from `CF-Connecting-IP`, which Cloudflare sets and which survives a proxy in
between (such as Traefik) that rewrites `X-Forwarded-For`. A request that did not come
through a Cloudflare address never has `CF-Connecting-IP` read, so a client that
reaches the origin directly cannot choose its address with it.

Behind Cloudflare and a proxy on the Docker network (the Coolify host uses Docker's
pool `10.0.0.0/16`, `docs/deploy.md`):

```
DIAGROVE_TRUSTED_PROXIES=10.0.0.0/16,cloudflare
```

Without `cloudflare` every visitor coming through Cloudflare is seen as the edge
address that reached the proxy, so they share per-IP limits (DP-12 F2). Two limits
remain: anything that connects from a Cloudflare address (a Cloudflare Worker, for
one) is trusted to name the client, and the origin should accept connections only
from Cloudflare (DP-12 F8).

## Test clock, purge and audit

With `DIAGROVE_TEST_CLOCK=1` (and only then; the server refuses to start with it unless
the host of `DIAGROVE_PUBLIC_URL` is `localhost`, `127.0.0.1` or `[::1]`), these routes
exist; without it they answer 404. They need no authentication and no CSRF header, and
are not counted against the per-IP rate limit.

| Route | Body | Result |
|---|---|---|
| `GET /api/test/clock` | | 200 `{"now"}` |
| `POST /api/test/clock` | `{"advance_seconds": n}` | Moves the server clock forward `n` seconds (never back), runs the purge at the new time, then 200 `{"now"}` |
| `POST /api/test/purge` | | Runs the purge job now; 204 |
| `GET /api/test/audit?after=<seq>` | | 200 `{"rows":[{"seq","time","actor":{"kind","id"},"ip","action","target","detail"}]}`, `seq > after` (default 0), ascending |

Everything time-based follows this clock: session idle (14 days) and absolute (30 days)
expiry, link and token expiry, the token-use day, the sign-in state lifetime (10
minutes), rate-limit windows, the deletion grace period (30 days) and audit retention
(1 year). An identity provider used with an advanced clock must issue ID tokens whose
`exp` is valid against it. Outside tests the purge runs by itself every hour.

## Choices within the contract

08 (as amended on 2026-12-20 and 2026-12-21) settles most behaviour; these are the remaining choices:

- `If-Match` accepts `"n"`, `W/"n"` or `n`. A missing title on create is `Untitled`.
- Signed out, document routes answer 401 `unauthenticated`; signed in without access,
  404 `not_found`.
- A token on grant and link changes answers 403 `forbidden` (09: a token never manages
  grants or links). Since 08's fourth amendment (2026-12-21): only an `edit` token for
  all documents may create; an `edit` token may rename a document it covers and its
  user may edit; deleting a document and reading its grants or links are session-only
  routes, so any token gets 403 `forbidden` there before the document is looked up.
- Routes open to anyone (`/healthz`, `/version.json`, `/auth/providers`,
  `/auth/{provider}/start`, `/s/{link}`, `/api/links/{link}/document`,
  `/api/links/{link}/images/{hash}`) ignore
  `Authorization` entirely (fourth amendment): a live, dead or malformed token there is
  answered as signed out, and only the session cookie counts. So a token on an edit
  link is sent to sign in, like any signed-out caller.
- Account deletion keeps the account's tokens, which answer 403 `disabled` like any
  disabled user's; the purge deletes them with the documents (then 401), and an admin
  restore within 30 days brings them back.
- JWKS is cached for an hour. A token whose key is unknown or does not verify forces
  one refetch, at most once a minute per provider by the server clock.
- A `read` token reports its role as at most `viewer` (`X-Diagrove-Role`, `role` fields),
  even on its user's own documents.
- `return_to` that is not a local path: `GET /auth/{p}/start` answers 400 `invalid`.
  `POST /auth/{p}/link/start` takes an optional `?return_to=`.
- A view link is served the editor's page whether or not public links are on; with
  public links off and signed out, `GET /api/links/{link}/document` answers 401.
- `GET /api/images/{hash}?link=<view link>` lets signed-out view-link readers load images,
  as does `GET /api/links/{link}/images/{hash}` (seventh amendment), which answers like
  `GET /api/links/{link}/document` (401 with public links off and signed out) and does
  not seal first.
- Who may bring an image into a document (seventh amendment): each version records the
  images it admitted when it was stored. The people who made a change are the HTTP
  caller for `create`, `save` and `restore` (with the editors since the last version),
  and for an `auto` seal every (user, token) whose update was accepted since the last
  version. Such a person could read an image if it is in the set of a live document
  they own or hold a grant on (this document included; links and admin rights do not
  count), or if a document's set holds it from their own upload (uploads record their
  uploader; those before migration 0006 record no one). With a token both tests are
  limited to the token's documents.
- Linking an identity that already belongs to another account is refused with reason
  `identity_in_use`.
- Audit rows may also carry `document_created`, `document_saved`, `document_renamed`,
  `document_deleted`, `image_uploaded` and `account_exported` (09: agent writes are
  audited). Refusals are one row each: `signup_refused` for a new identity, else
  `sign_in_failed`; account deletion writes `account_deleted` and `account_disabled`.
- The export zip holds `documents/<title> (<id>).drawio`, `images/<hash>.<ext>` and
  `manifest.json` (`{"user","email","documents":[{"id","title","version","updated_at","file","images"}]}`).

## Tests

```bash
docker run -d --name diagrove-test-pg -e POSTGRES_USER=diagrove -e POSTGRES_PASSWORD=diagrove-test -p 127.0.0.1:55432:5432 postgres:17
DIAGROVE_TEST_DATABASE_URL=postgres://diagrove:diagrove-test@127.0.0.1:55432/postgres cargo test -p diagrove-server
```

The S3 and Valkey tests (`tests/s3_valkey.rs`, and `crates/store/tests/s3.rs`) run
when their services are given, with the images `docker-compose.yml` uses:

```bash
printf '{"identities":[{"name":"t","credentials":[{"accessKey":"testkey","secretKey":"testsecret"}],"actions":["Read","Write","List","Tagging","Admin"]}]}' > s3.json
docker run -d --name diagrove-test-s3 -p 127.0.0.1:58333:8333 -v "$PWD/s3.json:/etc/s3.json:ro" --entrypoint /bin/sh chrislusf/seaweedfs:4.58 -c 'weed server -dir=/data -volume.max=0 -s3 -s3.port=8333 -s3.config=/etc/s3.json & until echo s3.bucket.list | weed shell >/dev/null 2>&1; do sleep 1; done; echo "s3.bucket.create -name diagrove" | weed shell; wait'
docker run -d --name diagrove-test-valkey -p 127.0.0.1:56379:6379 valkey/valkey:9.2.2-alpine
DIAGROVE_TEST_S3_ENDPOINT=http://127.0.0.1:58333 DIAGROVE_TEST_S3_BUCKET=diagrove \
DIAGROVE_TEST_S3_ACCESS_KEY=testkey DIAGROVE_TEST_S3_SECRET_KEY=testsecret \
DIAGROVE_TEST_REDIS_URL=redis://127.0.0.1:56379/0 \
DIAGROVE_TEST_DATABASE_URL=postgres://diagrove:diagrove-test@127.0.0.1:55432/postgres \
cargo test -p diagrove-server -p diagrove-store
```

Each test creates its own database and runs the server in-process against a fake OIDC
issuer and a fake GitHub that the test controls. Without `DIAGROVE_TEST_DATABASE_URL` the
database tests print a notice and pass without running; the unit tests still run.

Queries are built at run time (`sqlx::query_as`), not checked against a database at
compile time, so the workspace builds without a database or an offline query cache;
these tests are what exercise every query.
