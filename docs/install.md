# Installing Diagrove

This guide takes you from nothing to a running Diagrove server that people can sign
in to. It is written for someone who has not seen the project before. Two companion
guides cover what comes after: [upgrade.md](upgrade.md) (new versions, backups and
restore) and [admin.md](admin.md) (running the instance day to day).

Contents:

- [What you are installing](#what-you-are-installing)
- [Requirements](#requirements)
- [Quick start](#quick-start)
- [A minimal install: only the server and Postgres](#a-minimal-install-only-the-server-and-postgres)
- [Signing in](#signing-in)
- [Naming the admin](#naming-the-admin)
- [Who may create an account](#who-may-create-an-account)
- [Running behind a reverse proxy with TLS](#running-behind-a-reverse-proxy-with-tls)
- [Image storage and rate-limit counters](#image-storage-and-rate-limit-counters)
- [Health and version endpoints](#health-and-version-endpoints)
- [Privacy and terms pages](#privacy-and-terms-pages)
- [Settings](#settings)
- [When the server does not start](#when-the-server-does-not-start)

## What you are installing

Diagrove is one server program, `diagrove-server`. It serves the editor (a web page
that runs in the browser), a read-only viewer, sign-in, the HTTP API, real-time
co-editing over WebSocket, and an API for AI agents. It keeps accounts and documents
in a Postgres database.

It ships as a Docker Compose stack, defined by `docker-compose.yml` at the top of the
repository:

| Service | What it is | Stores its data in | Required |
|---|---|---|---|
| `diagrove` | The server, built from this repository's `Dockerfile`; listens on port 8080 inside the stack | volume `diagrove-data` | yes |
| `postgres` | Postgres 17: accounts, documents, version history, sharing, the audit log | volume `postgres-data` | yes |
| `seaweedfs` | S3-compatible object storage for images placed in diagrams | volume `seaweedfs-data` | no |
| `valkey` | Counters for rate limits (Valkey is a Redis-compatible store) | volume `valkey-data` | no |

Only `diagrove` takes requests from outside. The other three publish no ports and
can be reached only from inside the stack. Each service has CPU and memory limits
(1 CPU and 512 MB for the server and for Postgres), so the stack cannot starve a
shared host.

There is no published container image yet: you build the image from a clone of the
repository. There is also no built-in backup; see
[upgrade.md](upgrade.md#backups) before you put anything you care about on the
server.

## Requirements

- A host with Docker and Docker Compose v2 (`docker compose version` prints a
  version).
- `git`, to fetch the source.
- For the first build: an internet connection, several gigabytes of free disk for
  the Rust toolchain and build caches, and some patience. The build compiles the
  editor to WebAssembly and the server to a native binary, which takes from several
  minutes to much longer on a small machine. Later builds reuse the caches.
- For anything beyond trying it on your own computer: a domain name and a reverse
  proxy that terminates TLS (HTTPS) in front of the server. The session cookie is
  always marked `Secure`, so browsers only send it over HTTPS. Some browsers also
  accept it on `http://localhost`, which is what makes the quick start below work;
  do not expect plain HTTP to work anywhere else.
- At least one sign-in provider: a GitHub OAuth app or an OpenID Connect provider
  (Google, Keycloak, Authentik, Okta and so on). Diagrove has no passwords of its
  own. Without a provider the editor still opens and saves `.drawio` files on the
  visitor's own computer, but nobody can sign in, so nothing is stored on the
  server.
- Outbound HTTPS from the server to the sign-in provider.

## Quick start

Fetch the source and enter it:

```bash
git clone https://github.com/spencerjireh/diagrove.git
```

```bash
cd diagrove
```

To install a release rather than the newest development state, check out its tag
(see [upgrade.md](upgrade.md#versions-and-tags)), for example:

```bash
git checkout v0.5.0
```

Create your settings file from the example:

```bash
cp .env.example .env
```

Open `.env` in an editor and fill in at least these:

| Variable | What to put there |
|---|---|
| `DIAGROVE_PUBLIC_URL` | The address people will type, such as `https://diagrams.example.com`. Leave `http://localhost:8080` to try it on your own computer |
| `POSTGRES_PASSWORD` | A new random password of letters and digits only: `openssl rand -hex 24` |
| `DIAGROVE_SESSION_SECRET` | At least 32 random bytes in base64: `openssl rand -base64 48` |
| `SEAWEEDFS_ACCESS_KEY`, `SEAWEEDFS_SECRET_KEY` | Two new random strings: `openssl rand -hex 16` and `openssl rand -hex 32` |
| `VALKEY_PASSWORD` | A new random password of letters and digits only: `openssl rand -hex 24` |
| `DIAGROVE_PROVIDERS` and the matching client id and secret | See [Signing in](#signing-in) |
| `DIAGROVE_ADMIN_EMAILS` | Your own email address as your sign-in provider reports it; see [Naming the admin](#naming-the-admin) |

Check that the file is well formed (this prints nothing when it is):

```bash
docker compose config --quiet
```

Build the image and start everything:

```bash
docker compose up -d --build
```

Watch the services come up; each should reach `healthy`:

```bash
docker compose ps
```

Then check the server itself. This prints `ok` once the server can reach the
database:

```bash
curl -fsS http://localhost:8080/healthz
```

Open <http://localhost:8080> in a browser. The editor loads; the sign-in menu lists
the providers you configured.

`docker-compose.override.yml`, which Compose reads automatically next to
`docker-compose.yml`, is what publishes the server on the host, at `127.0.0.1:8080`
by default. Set `DIAGROVE_HTTP_BIND` in `.env` to publish it elsewhere, for example
`127.0.0.1:9000`. If you change the port for a local trial, change
`DIAGROVE_PUBLIC_URL` to match, or sign-in and saving will be refused.

To stop the stack and keep its data:

```bash
docker compose down
```

Never add `-v` to that command unless you mean to delete every account and
document: `-v` removes the volumes.

## A minimal install: only the server and Postgres

SeaweedFS and Valkey are optional. Without them the server keeps images as files on
its own volume and counts rate limits in memory, which is fine for a small
single-server instance.

In `.env`, uncomment these two lines so that both are set to empty:

```text
DIAGROVE_S3_ENDPOINT=
DIAGROVE_REDIS_URL=
```

You can then leave `SEAWEEDFS_ACCESS_KEY`, `SEAWEEDFS_SECRET_KEY` and
`VALKEY_PASSWORD` empty. Start only the two required services by naming them:

```bash
docker compose up -d --build diagrove postgres
```

A plain `docker compose up -d` would start all four, and the two optional ones
would then fail and restart in a loop for lack of their passwords, so keep naming
the services (also when you upgrade).

The server's log says which storage it uses:

```bash
docker compose logs diagrove | grep storage
```

It prints a line with `images="disk"` and `counters=Memory` for the minimal
install, or `images="s3"` and `counters=Valkey` for the full stack.

You can move from the minimal install to S3 storage later: images already on disk
keep working and are copied to the bucket as they are read. Moving back from S3 to
disk is not supported by the server; you would have to copy the objects yourself.

## Signing in

People sign in through an outside provider. You register Diagrove with the provider
as an OAuth application, and give Diagrove the client id and secret the provider
issues.

`DIAGROVE_PROVIDERS` lists the provider ids that are switched on, separated by
commas. The compose file knows three ids:

| Id | Provider | Callback URL to register |
|---|---|---|
| `github` | GitHub | `<DIAGROVE_PUBLIC_URL>/auth/github/callback` |
| `google` | Google (OpenID Connect, issuer `https://accounts.google.com`) | `<DIAGROVE_PUBLIC_URL>/auth/google/callback` |
| `oidc` | Any other OpenID Connect provider | `<DIAGROVE_PUBLIC_URL>/auth/oidc/callback` |

The callback URL (providers also call it the redirect URI) must match exactly:
scheme, host, port and path, with no trailing slash. With
`DIAGROVE_PUBLIC_URL=https://diagrams.example.com` the GitHub callback is
`https://diagrams.example.com/auth/github/callback`. The server always builds it
from `DIAGROVE_PUBLIC_URL`, never from the address of the incoming request.

A provider listed in `DIAGROVE_PROVIDERS` must have its client id and secret set,
or the server refuses to start and names the missing variable.

Diagrove only accepts a person whose provider says their email address is
verified. Accounts are keyed by that email: someone who signs in through two
providers with the same verified email gets one account.

### GitHub

1. On GitHub, open Settings, Developer settings, OAuth Apps, and choose New OAuth
   App. (For an organisation-owned app, start from the organisation's settings.)
2. Set the homepage URL to your public URL and the authorization callback URL to
   `<DIAGROVE_PUBLIC_URL>/auth/github/callback`. Leave device flow off.
3. Register the application, then generate a client secret.
4. In `.env`:

   ```text
   DIAGROVE_PROVIDERS=github
   DIAGROVE_PROVIDER_GITHUB_CLIENT_ID=<the client id>
   DIAGROVE_PROVIDER_GITHUB_CLIENT_SECRET=<the client secret>
   ```

A GitHub OAuth app has a single callback URL, so each instance (a test server and
a production server, say) needs its own app.

Diagrove asks GitHub for the scopes `read:user` and `user:email` and uses the
account's primary email address, which must be verified on GitHub.

### A generic OpenID Connect provider

This works with any provider that publishes a discovery document.

1. In your provider, create a client (also called an application) of the
   confidential, web or "regular web application" kind, using the authorization
   code flow.
2. Register the redirect URI `<DIAGROVE_PUBLIC_URL>/auth/oidc/callback`.
3. Allow the scopes `openid`, `email` and `profile`.
4. Note the issuer URL, the client id and the client secret, and put them in
   `.env`:

   ```text
   DIAGROVE_PROVIDERS=oidc
   DIAGROVE_PROVIDER_OIDC_NAME=Company sign-in
   DIAGROVE_PROVIDER_OIDC_ISSUER=https://id.example.com/realms/main
   DIAGROVE_PROVIDER_OIDC_CLIENT_ID=<the client id>
   DIAGROVE_PROVIDER_OIDC_CLIENT_SECRET=<the client secret>
   ```

`DIAGROVE_PROVIDER_OIDC_NAME` is the text on the sign-in button.

What the server expects of the provider:

- The issuer URL must use `https`. The server fetches
  `<issuer>/.well-known/openid-configuration` from it, and the `issuer` value in
  that document must equal the URL you configured (a trailing slash is ignored).
  If you are unsure of the issuer, open that address in a browser and copy the
  `issuer` value.
- The server uses the authorization code flow with PKCE (`S256`) and authenticates
  to the token endpoint with the client secret (HTTP Basic, or as a form field
  when the provider only offers that).
- The ID token or the userinfo endpoint must carry `email` together with
  `email_verified: true`. A provider that does not mark emails as verified cannot
  be used: every sign-in ends on a page saying the email is not verified.

### Google

Google is an OpenID Connect provider with its issuer already filled in. Create an
OAuth client of type "Web application" in the Google Cloud console, register
`<DIAGROVE_PUBLIC_URL>/auth/google/callback` as an authorised redirect URI, and
set:

```text
DIAGROVE_PROVIDERS=google
DIAGROVE_PROVIDER_GOOGLE_CLIENT_ID=<the client id>
DIAGROVE_PROVIDER_GOOGLE_CLIENT_SECRET=<the client secret>
```

The consent screen needs only the scopes `openid`, `email` and `profile`.

### Several providers, or more than one of a kind

List several ids to offer several buttons: `DIAGROVE_PROVIDERS=github,google`.

The server itself accepts any provider id made of lower-case letters, digits, `-`
and `_`, configured by `DIAGROVE_PROVIDER_<ID>_KIND` (`github` or `oidc`) and the
other `DIAGROVE_PROVIDER_<ID>_*` variables in [Settings](#settings); its callback
is `/auth/<id>/callback`. The compose file passes only the three ids above, so a
fourth provider (a second OIDC provider, or GitHub Enterprise Server through
`DIAGROVE_PROVIDER_<ID>_AUTH_URL` and `_API_URL`) needs the extra variables added
as shown under
[Settings the compose file does not pass](#settings-the-compose-file-does-not-pass).

### Checking the sign-in setup

After a restart, this lists the providers the server offers:

```bash
curl -fsS http://localhost:8080/auth/providers
```

And this shows where a sign-in would send the browser, without following it. The
`redirect_uri` in the printed address is the callback URL the provider must have
on file:

```bash
curl -s -o /dev/null -w '%{redirect_url}\n' http://localhost:8080/auth/github/start
```

## Naming the admin

There is no setup screen and no first-user rule. An admin is named by email in the
configuration:

```text
DIAGROVE_ADMIN_EMAILS=you@example.com,colleague@example.com
```

- An account becomes an admin when its owner signs in with a verified email that
  is in the list. If you add someone who already has an account, they become an
  admin at their next sign-in (sign out and in again).
- Emails in the list may always create an account, whatever the signup mode, so
  the default `invite` mode does not lock you out of a new instance.
- Removing an email from the list does **not** take the admin right away from an
  account that already has it. [admin.md](admin.md#taking-the-admin-right-away)
  shows how to do that in the database.

What an admin can do, and how, is in [admin.md](admin.md).

## Who may create an account

`DIAGROVE_SIGNUP` decides who may create a new account by signing in for the first
time. Existing accounts are not affected by it.

| Mode | Who may sign up |
|---|---|
| `open` | Anyone with a verified email at one of your providers |
| `invite` (the default) | Only emails in `DIAGROVE_ADMIN_EMAILS`, emails an admin has invited, and emails that someone has shared a document with |
| `allowlist` | Everyone `invite` admits, plus the emails and whole domains in `DIAGROVE_SIGNUP_ALLOW` |

`DIAGROVE_SIGNUP_ALLOW` is a comma-separated list of full addresses and `@domain`
entries:

```text
DIAGROVE_SIGNUP=allowlist
DIAGROVE_SIGNUP_ALLOW=@example.com,contractor@example.org
```

Two things to know:

- In `invite` mode, sharing a document with an email address also lets that person
  sign up. Anyone with an account can therefore bring others in.
- An admin can change the signup mode and the allow list while the server runs
  (see [admin.md](admin.md#signup-mode-allow-list-and-public-links)). Such a change
  is stored in the database and from then on **wins over the value in `.env`**.

A person who is refused sees a page that says why and no account is created.

## Running behind a reverse proxy with TLS

For real use, put a reverse proxy in front of the server. The proxy holds the
certificate and speaks HTTPS to browsers; it speaks plain HTTP to Diagrove.

1. Set `DIAGROVE_PUBLIC_URL` to the HTTPS address, for example
   `https://diagrams.example.com`, and register the provider callback URLs with
   that address.
2. Decide how the proxy reaches the server:
   - Proxy on the same host, outside Docker: keep `docker-compose.override.yml`
     and point the proxy at `127.0.0.1:8080` (or whatever `DIAGROVE_HTTP_BIND`
     says). Keep the bind address on `127.0.0.1` so the server is not reachable
     around the proxy.
   - Proxy as a container: delete `docker-compose.override.yml` so nothing is
     published on the host, attach the proxy to the stack's network, and route to
     the service `diagrove` on port 8080.
3. Tell Diagrove which addresses are your proxy, with
   `DIAGROVE_TRUSTED_PROXIES` (below).

### What the server needs from the proxy

- **WebSocket upgrades.** Real-time editing uses WebSocket connections to
  `/api/documents/<id>/sync` and `/api/links/<link>/sync`. The proxy must pass the
  `Upgrade` and `Connection` headers and the `Sec-WebSocket-Protocol` header
  (the subprotocol is `diagrove-sync.1`).
- **The `Origin` header, unchanged.** The server compares it with
  `DIAGROVE_PUBLIC_URL` on every change made from a browser and on every
  WebSocket. A proxy that rewrites or strips `Origin` breaks saving and live
  editing.
- **`X-Forwarded-For`** with the client's address, so that per-address rate limits
  and the audit log see real clients (see the next section).
- **Request bodies of at least 10 MB.** A saved document and an uploaded image may
  each be up to 10 MB. Many proxies default to less (nginx to 1 MB).
- **Idle connections left open for at least a minute.** The server sends a
  WebSocket ping every 20 seconds, so a proxy that closes idle connections after
  60 seconds or more is fine.

The server does not read the `Host`, `X-Forwarded-Proto` or `X-Forwarded-Host`
headers. Everything that depends on the public address comes from
`DIAGROVE_PUBLIC_URL`. When that URL is `https`, the server adds a
`Strict-Transport-Security` header to its responses itself; it also sets a
`Content-Security-Policy`, so do not add a second one at the proxy.

An nginx server block that meets these needs:

```nginx
server {
    listen 443 ssl;
    server_name diagrams.example.com;
    ssl_certificate     /etc/ssl/diagrams.example.com/fullchain.pem;
    ssl_certificate_key /etc/ssl/diagrams.example.com/privkey.pem;

    client_max_body_size 12m;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;
        proxy_read_timeout 120s;
    }
}
```

together with this, once, in the `http` block:

```nginx
map $http_upgrade $connection_upgrade {
    default upgrade;
    ''      close;
}
```

Other proxies (Caddy, Traefik, HAProxy) need the same things; most pass WebSocket
upgrades without extra configuration.

To check that WebSocket upgrades get through the proxy, send an upgrade request
without signing in:

```bash
curl -s -H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' -H 'Sec-WebSocket-Protocol: diagrove-sync.1' https://diagrams.example.com/api/documents/x/sync
```

The answer `{"error":"unauthenticated","message":"sign in first"}` means the
upgrade headers arrived (the server got as far as asking who you are). The answer
`{"error":"invalid","message":"not a WebSocket upgrade"}` means the proxy removed
them.

### Trusted proxies and the client address

The server uses the client's address for per-address rate limits and records it
with sessions and in the audit log. By default it uses the address of whatever
connected to it, which behind a proxy is the proxy: every visitor then shares one
rate limit.

`DIAGROVE_TRUSTED_PROXIES` is a comma-separated list of addresses and CIDR ranges
whose `X-Forwarded-For` header the server believes. It reads that header from the
right, skips trusted addresses, and takes the first address that is not trusted as
the client. A request from an address that is not in the list is never believed,
whatever headers it carries.

```text
DIAGROVE_TRUSTED_PROXIES=172.16.0.0/12
```

The address to trust is the one the server sees the proxy connect from. With a
proxy on the host that reaches the server through the published port, that is
usually the gateway address of the stack's Docker network, not `127.0.0.1`. To see
what the server actually sees, make one request through the proxy that leaves an
audit row and read its address back:

```bash
curl -s -o /dev/null https://diagrams.example.com/auth/github/callback
```

```bash
docker compose exec -T postgres psql -U diagrove -d diagrove -c "SELECT at, ip, action FROM audit_log ORDER BY id DESC LIMIT 3"
```

(Use any provider id you have configured in place of `github`.) The newest row is
a `sign_in_failed` with the address the server took for the client. If it shows
your proxy or a Docker address instead of your own, add that address or its range
to `DIAGROVE_TRUSTED_PROXIES`, restart, and try again until it shows your own
public address.

Trust as little as you can. Everything that connects from a trusted address is
believed about who the client is, so when you trust a Docker gateway address,
keep the published port bound to `127.0.0.1` (the default), where only programs
on the host itself can reach it.

Behind Cloudflare, add the entry `cloudflare`:

```text
DIAGROVE_TRUSTED_PROXIES=172.16.0.0/12,cloudflare
```

This trusts Cloudflare's published address ranges (a list compiled into the
server) and takes the client from the `CF-Connecting-IP` header for requests that
arrived through one of them. Use it only when the origin accepts connections from
Cloudflare alone; otherwise leave it out.

## Image storage and rate-limit counters

### Images

Images placed in diagrams are stored by content hash, either as files or in an S3
bucket.

- **On disk** (when `DIAGROVE_S3_ENDPOINT` is empty): under `images/` in the
  server's data directory, which in the compose stack is the `diagrove-data`
  volume.
- **In the bundled SeaweedFS** (the compose default): the server is pointed at
  `http://seaweedfs:8333` and the bucket named by `DIAGROVE_S3_BUCKET` (default
  `diagrove`), which the `seaweedfs` service creates when it starts. The data is
  on the `seaweedfs-data` volume.
- **In another S3-compatible store** (MinIO, Ceph, a cloud bucket): set the
  `DIAGROVE_S3_*` settings of the server. The server uses path-style addresses
  (`<endpoint>/<bucket>/<key>`), signs requests with AWS Signature Version 4, and
  only puts, gets, heads and deletes single objects under `images/`. The bucket
  must already exist. The compose file wires the access keys to the SeaweedFS
  variables and fixes the region to `us-east-1`, so for an outside store you set
  the server's variables yourself, as shown under
  [Settings the compose file does not pass](#settings-the-compose-file-does-not-pass),
  and leave the `seaweedfs` service out.

If the bucket cannot be reached, image uploads and image reads fail with a server
error while everything else keeps working. `/healthz` does not check image
storage.

### Rate-limit counters

Rate limits are counted either in the server's memory or in Valkey.

- **In memory** (when `DIAGROVE_REDIS_URL` is empty): counters are lost on restart,
  which only means limits start fresh.
- **In Valkey** (the compose default): counters survive a restart of the server.
  The URL has the form `redis://[:password@]host[:port][/db]`; TLS (`rediss://`)
  is not supported. Any Redis-compatible server works.

If Valkey is down, the server keeps answering and counts in memory until Valkey is
back; a warning is logged at most once a minute.

Run one server process per database. Several servers behind a load balancer are
not supported: live editing sessions live in one process.

## Health and version endpoints

Both are open to anyone and need no sign-in.

| Endpoint | Answer |
|---|---|
| `GET /healthz` | `200` with the body `ok` when the server can reach Postgres; `503` with `database unavailable` when it cannot. It checks nothing else (not image storage, not Valkey) |
| `GET /version.json` | `{"commit":"...","built":"..."}`: the git commit the image was built from and the build time in UTC |

The commit is only known if you pass it at build time; otherwise it reads
`unknown`:

```bash
SOURCE_COMMIT=$(git rev-parse HEAD) docker compose up -d --build
```

The compose file and the image both define a container health check that calls
`/healthz` every 30 seconds, so `docker compose ps` shows `healthy` or
`unhealthy` for the server.

## Privacy and terms pages

The built site includes two pages, `/legal/privacy/` and `/legal/terms/`, whose
source is in `crates/app/web/legal/`. They were written for the maintainer's own
hosted instance and name its practices, not yours. If your instance is open to
people outside your organisation, replace the two `index.html` files there with
your own text before you build the image.

## Settings

The server is configured only by environment variables whose names start with
`DIAGROVE_`. In the compose stack you set them in `.env`; the compose file passes
them to the server. A variable that is empty counts as not set.

The "In `.env`" column says how each setting reaches the server in the compose
stack: **yes** means you set it in `.env` under that name; **fixed** means the
compose file or the image sets it and you normally leave it alone; **add** means
the compose file does not pass it, and you add it as shown in
[Settings the compose file does not pass](#settings-the-compose-file-does-not-pass).

### Server settings

| Setting | Default | Required | In `.env` | Meaning |
|---|---|---|---|---|
| `DIAGROVE_PUBLIC_URL` | none (compose: `http://localhost:8080`) | yes | yes | The address people use: `http` or `https`, a host, an optional port, and nothing after it (no path, no query). Callback URLs are built from it, and the browser's `Origin` header must equal it |
| `DIAGROVE_SESSION_SECRET` | none | yes | yes | Base64 of at least 32 random bytes. Signs the short-lived cookie used during sign-in. Changing it only breaks sign-ins that are in progress at that moment |
| `DIAGROVE_DATABASE_URL` | none | yes | fixed | Postgres connection URL. The compose file builds it from `POSTGRES_USER`, `POSTGRES_PASSWORD` and `POSTGRES_DB` |
| `DIAGROVE_DATA_DIR` | none | yes | fixed (`/var/lib/diagrove`) | Directory for images when S3 is not used. Must be writable by the server |
| `DIAGROVE_STATIC_DIR` | `static` | no | fixed (`/srv/diagrove`) | Directory holding the built editor, the viewer and `version.json` |
| `DIAGROVE_LISTEN` | `0.0.0.0:8080` | no | fixed | Address and port the server listens on inside the container |
| `DIAGROVE_PROVIDERS` | empty | no | yes | Comma-separated ids of the sign-in providers in use. Each id may hold lower-case letters, digits, `-` and `_` |
| `DIAGROVE_PROVIDER_<ID>_KIND` | none | for each listed id | fixed for `github`, `google`, `oidc`; add for others | `github` or `oidc`. `<ID>` is the id in upper case with `-` written as `_` |
| `DIAGROVE_PROVIDER_<ID>_CLIENT_ID`, `DIAGROVE_PROVIDER_<ID>_CLIENT_SECRET` | none | for each listed id | yes for the three ids | The OAuth client the provider issued |
| `DIAGROVE_PROVIDER_<ID>_ISSUER` | none | for each listed `oidc` id | yes for `oidc`; fixed for `google` | The OpenID Connect issuer URL; `https` only |
| `DIAGROVE_PROVIDER_<ID>_NAME` | the id | no | yes for `oidc`; fixed for `github` and `google` | Text on the sign-in button |
| `DIAGROVE_PROVIDER_<ID>_AUTH_URL` | `https://github.com` | no | add | `github` kind only: the base address for the authorisation and token requests (for GitHub Enterprise Server) |
| `DIAGROVE_PROVIDER_<ID>_API_URL` | `https://api.github.com` | no | add | `github` kind only: the base address of the API used to read the user and their emails |
| `DIAGROVE_ADMIN_EMAILS` | empty | no | yes | Comma-separated emails that become admins when they sign in, and that may always sign up |
| `DIAGROVE_SIGNUP` | `invite` | no | yes | `open`, `invite` or `allowlist`. An admin's change in the running server overrides it |
| `DIAGROVE_SIGNUP_ALLOW` | empty | no | yes | For `allowlist`: comma-separated emails and `@domain` entries. An admin's change overrides it |
| `DIAGROVE_PUBLIC_LINKS` | `true` | no | yes | `true` or `false`: whether view links work for people who are not signed in. An admin's change overrides it |
| `DIAGROVE_QUOTA_DOCUMENTS` | `200` | no | yes | Most documents one person may own. A whole number, 0 or more |
| `DIAGROVE_QUOTA_BYTES` | `524288000` (500 MB) | no | yes | Most bytes one person may store: every kept version of every document they own, plus images. A whole number of bytes |
| `DIAGROVE_HISTORY_VERSIONS` | `100` | no | yes | Most versions kept per document; at least 2 |
| `DIAGROVE_TRUSTED_PROXIES` | empty | no | yes | Comma-separated addresses and CIDR ranges of your reverse proxy, plus the optional entry `cloudflare` |
| `DIAGROVE_RATE_<BUCKET>` | see [admin.md](admin.md#rate-limits) | no | add | A rate limit as `<count>/<seconds>`, both above 0, for example `DIAGROVE_RATE_SAVE=1200/3600` |
| `DIAGROVE_S3_ENDPOINT` | empty (compose: `http://seaweedfs:8333`) | no | yes | `http` or `https` address of an S3-compatible store for images. Empty keeps images on disk |
| `DIAGROVE_S3_BUCKET` | none (compose: `diagrove`) | with an endpoint | yes | The bucket; it must exist |
| `DIAGROVE_S3_REGION` | `us-east-1` | no | fixed | Region used when signing requests |
| `DIAGROVE_S3_ACCESS_KEY`, `DIAGROVE_S3_SECRET_KEY` | none | with an endpoint | fixed to `SEAWEEDFS_ACCESS_KEY` and `SEAWEEDFS_SECRET_KEY` | Credentials for the bucket |
| `DIAGROVE_REDIS_URL` | empty (compose: the bundled Valkey) | no | yes | `redis://[:password@]host[:port][/db]` of a Valkey or Redis server for rate-limit counters. Empty keeps them in memory |
| `DIAGROVE_LOG` | `info` | no | yes | Log filter: `error`, `warn`, `info`, `debug` or `trace`. A value the server cannot parse is ignored and `info` is used |
| `DIAGROVE_CONFIG_FILE` | none | no | add | Path of a file of `KEY=value` lines (`#` starts a comment) read at start; a variable in the environment wins over the same key in the file |
| `DIAGROVE_TEST_CLOCK` | off | no | never | For the project's own tests. It opens unauthenticated routes that move the server's clock; the server refuses to start with it unless the public URL is on `localhost`. Never set it |

### Variables read only by the compose file

| Variable | Default | Required | Meaning |
|---|---|---|---|
| `POSTGRES_PASSWORD` | none | yes | Password of the database user. Used when the database volume is first created, and in the server's connection URL. Letters and digits only |
| `POSTGRES_USER`, `POSTGRES_DB` | `diagrove` | no | Database user and database name |
| `SEAWEEDFS_ACCESS_KEY`, `SEAWEEDFS_SECRET_KEY` | none | while `seaweedfs` runs | Credentials the bundled SeaweedFS accepts and the server uses |
| `VALKEY_PASSWORD` | none | while `valkey` runs | Password of the bundled Valkey. Letters and digits only |
| `DIAGROVE_HTTP_BIND` | `127.0.0.1:8080` | no | Host address and port where `docker-compose.override.yml` publishes the server |
| `SOURCE_COMMIT` | `unknown` | no | Build-time only: the commit reported by `/version.json` |

`POSTGRES_PASSWORD` takes effect only when Postgres first creates its data. To
change the password later, change it in the database as well
(`ALTER USER ... PASSWORD ...`), then in `.env`.

### What a bad value does

The server checks every setting when it starts. If one is missing or wrong it
prints one line that names the setting, such as

```text
diagrove-server: configuration error: DIAGROVE_SESSION_SECRET is required
```

and exits with status 2. Because the compose file restarts the server unless it
was stopped, a bad setting shows up as a `diagrove` container that keeps
restarting; `docker compose logs diagrove` shows the line. Nothing is half-applied:
the server either starts with every setting valid or does not start.

Things it refuses: a public URL with a path or that is not `http`/`https`; a
session secret that is not base64 or decodes to fewer than 32 bytes; an unknown
signup mode; a provider id with other characters; a listed provider without its
kind, client id or client secret; an OIDC issuer that is not `https`; a quota or
history size that is not a whole number of 0 or more (history at least 2); a
trusted-proxy entry that is not an address, a range or `cloudflare`; a rate that is
not `<count>/<seconds>`; an S3 endpoint without bucket and keys; a Redis URL that
is not `redis://`.

### Settings the compose file does not pass

The compose file passes a fixed list of variables to the server. To set one that
is marked **add** above, or to replace one that is **fixed**, put it in
`docker-compose.override.yml` under the `diagrove` service. Compose merges that
file into `docker-compose.yml` automatically. For example, to change two rate
limits and store images in an outside S3 bucket:

```yaml
services:
  diagrove:
    ports:
      - "${DIAGROVE_HTTP_BIND:-127.0.0.1:8080}:8080"
    environment:
      DIAGROVE_RATE_SAVE: "1200/3600"
      DIAGROVE_RATE_EXPORT: "6/3600"
      DIAGROVE_S3_ENDPOINT: https://s3.example.com
      DIAGROVE_S3_BUCKET: diagrove-images
      DIAGROVE_S3_REGION: eu-central-1
      DIAGROVE_S3_ACCESS_KEY: ${S3_ACCESS_KEY}
      DIAGROVE_S3_SECRET_KEY: ${S3_SECRET_KEY}
```

with `S3_ACCESS_KEY` and `S3_SECRET_KEY` in `.env`. `docker compose config` prints
the merged result, so you can see exactly what the server will get.
`docker-compose.override.yml` is a tracked file of the repository; if you edit it,
`git pull` may ask you to merge your changes when the project changes the file.

## When the server does not start

| What you see | Likely cause |
|---|---|
| `diagrove` keeps restarting; the log says `configuration error: ...` | A setting is missing or wrong; the line names it |
| `diagrove` keeps restarting; the log says `storage error: ...` | The server cannot connect to Postgres or apply a database migration. Check `POSTGRES_PASSWORD` (changing it in `.env` after the first start does not change the database) |
| `postgres` keeps restarting | `POSTGRES_PASSWORD` is empty |
| `seaweedfs` or `valkey` keeps restarting with `set SEAWEEDFS_ACCESS_KEY` or `set VALKEY_PASSWORD` | Their passwords are empty; fill them in or use the minimal install |
| `/healthz` answers, the editor loads, but sign-in ends on a refusal page | See [admin.md](admin.md#troubleshooting) |

More failures, and how to read the logs, are in
[admin.md](admin.md#troubleshooting).
