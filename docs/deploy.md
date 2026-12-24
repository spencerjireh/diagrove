# Deploying Diagrove

Diagrove runs as one Docker Compose stack, defined by `docker-compose.yml` at the
repository root. The same file is used for a local stack, for a self-hosted
install behind any reverse proxy, and for deployments on Coolify. Examples use
`https://diagrove.example.com` (production) and `https://diagrove-dev.example.com`
(development).

A running instance serves the editor at `/`, the read-only viewer at `/viewer/`,
and `/version.json` with the commit it was built from. Bundled sample diagrams
open with `/?file=samples/<name>.drawio`.

## The stack

Each service has a named volume and CPU and memory limits, so the stack cannot
starve a shared host.

| Service | Image | Volume | Limits | Required |
|---|---|---|---|---|
| `diagrove` | built from `Dockerfile`: `diagrove-server` on port 8080, health check `/healthz` | `diagrove-data` | 1 CPU, 512 MB | yes |
| `postgres` | `postgres:17` | `postgres-data` | 1 CPU, 512 MB | yes |
| `seaweedfs` | `chrislusf/seaweedfs:4.58`, S3 gateway on 8333; creates the bucket `DIAGROVE_S3_BUCKET` at start | `seaweedfs-data` | 0.5 CPU, 384 MB | no |
| `valkey` | `valkey/valkey:9.2.2-alpine`, password `VALKEY_PASSWORD`, at most 64 MB of keys | `valkey-data` | 0.25 CPU, 128 MB | no |

- Only `diagrove` accepts requests from outside. Postgres, SeaweedFS and Valkey
  publish no ports and are reachable only inside the stack's network.
- `diagrove` waits for Postgres to be healthy, but not for SeaweedFS or Valkey.
- With `DIAGROVE_S3_*` set, images are stored in the S3 bucket; otherwise on the
  `diagrove-data` volume. With `DIAGROVE_REDIS_URL` set, rate-limit counters are
  kept in Valkey; otherwise in memory. By default the compose file points both at
  the bundled services.
- The server runs as an unprivileged user with no capabilities and applies
  database migrations at start. `/healthz` answers 200 `ok` only while Postgres
  answers, otherwise 503.
- `Dockerfile` has two variants, chosen by the build argument `DIAGROVE_IMAGE`:
  `server` (set by the compose file) and `web`, the default, an nginx image that
  serves only the static editor and viewer on port 80 (`deploy/nginx.conf`).

## Backups

The stack includes no backups. Data lives on the named volumes, which survive
redeploys and `docker compose down` (but not `down -v`). Back up at least the
Postgres database (accounts, documents, history, sharing) and the image storage:
the `seaweedfs-data` volume, or `diagrove-data` when S3 is not used. Valkey holds
only rate-limit counters. A database dump from the running stack:

```bash
docker compose exec -T postgres pg_dump -U diagrove -d diagrove -Fc > "diagrove-$(date +%F).dump"
```

Restore with `pg_restore` into an empty database. Copy the image volumes while
their service is stopped, or use your host's volume snapshots. Test restores
before relying on them.

## Running it yourself

You need Docker with Compose v2, and HTTPS in front of the server for anything
beyond local use (session cookies are `Secure`).

```bash
cp .env.example .env
```

Fill in `.env`. At minimum: `DIAGROVE_PUBLIC_URL`, `POSTGRES_PASSWORD` (letters
and digits only; it goes into a connection URL), `DIAGROVE_SESSION_SECRET`
(`openssl rand -base64 48`), and one sign-in provider (see "OAuth applications").
For the optional services also `SEAWEEDFS_ACCESS_KEY`, `SEAWEEDFS_SECRET_KEY` and
`VALKEY_PASSWORD`. Then start the stack:

```bash
docker compose up -d
```

To run without SeaweedFS and Valkey, set `DIAGROVE_S3_ENDPOINT=` and
`DIAGROVE_REDIS_URL=` (empty) in `.env` and start only the required services:

```bash
docker compose up -d diagrove postgres
```

`docker-compose.override.yml`, which Compose reads automatically, publishes the
server on `127.0.0.1:8080`; `DIAGROVE_HTTP_BIND` changes the address.

To update, pull and rebuild. Compose recreates only services whose image or
configuration changed. Take a database dump first: an older server may not start
against a database a newer one has migrated.

```bash
git pull
```

```bash
docker compose up -d --build
```

## Configuration

`.env.example` lists every variable `docker-compose.yml` reads. The meaning and
default of each `DIAGROVE_*` key, including rate limits, S3 and Valkey, are in
`crates/server/README.md` and `docs/specs/08-collaboration-and-server.md`.

- Fixed in `docker-compose.yml`: `DIAGROVE_DATABASE_URL` (built from the Postgres
  settings), `DIAGROVE_DATA_DIR`, the provider kinds and Google's issuer.
- Accounts: `DIAGROVE_SIGNUP` (`open`, `invite` or `allowlist`),
  `DIAGROVE_SIGNUP_ALLOW` (emails and `@domain` entries), `DIAGROVE_ADMIN_EMAILS`.
  A signup mode changed by an admin in the app takes precedence.
- Never set `DIAGROVE_TEST_CLOCK` on a deployment; the server refuses it unless the
  public URL is on localhost.

## Agents: the HTTP API and MCP

An agent works on documents with an agent token, which a signed-in person creates on
the tokens page (scope `read` or `edit`, all of their documents or chosen ones). The
routes are in `docs/specs/09-agent-api.md` ("Agent API contract"); nothing needs to be
switched on.

- HTTP: send `Authorization: Bearer <token>`. `GET /api/documents/{id}/pages`,
  `.../pages/{page}/outline`, `.../elements` and `.../image` read the live document;
  `POST /api/documents/{id}/ops` applies a batch of operations atomically; `GET
  /api/documents/{id}/export` downloads it as `.drawio`, SVG or PNG.
- MCP: point an MCP client at `https://<host>/mcp` (streamable HTTP, protocol revision
  2025-06-18) with the same bearer token. The endpoint is stateless: it issues no
  session id and answers every `POST` with one JSON response, so it needs no sticky
  routing and no long-lived connection through a proxy. It offers eight tools
  (`list_documents`, `create_document`, `list_pages`, `read_outline`, `read_elements`,
  `view_page`, `apply_operations`, `export_document`).

Each batch counts as one save in `DIAGROVE_RATE_SAVE`, and every request with a token
in `DIAGROVE_RATE_TOKEN`. A request body for a batch may be up to 4 MiB (5 MiB through
`/mcp`): a proxy in front of the server must allow that. Edits made with a token show
up live for people who have the document open, with the token listed as an agent, and
in version history under the token's name.

## Behind a reverse proxy or Cloudflare

Delete `docker-compose.override.yml` (or bind it to an address only the proxy can
reach), route the domain to the `diagrove` service on port 8080, and terminate TLS
at the proxy.

The server uses the client address for per-IP rate limits, sessions and the audit
log. It reads `X-Forwarded-For` only from peers in `DIAGROVE_TRUSTED_PROXIES`, a
comma-separated list of addresses and CIDR ranges. Behind Cloudflare add the entry
`cloudflare`: Cloudflare's published ranges are then trusted and the client is
taken from `CF-Connecting-IP`. For a proxy on a Docker network in `10.0.0.0/16`:

```text
DIAGROVE_TRUSTED_PROXIES=10.0.0.0/16,cloudflare
```

Without `cloudflare`, visitors arriving through Cloudflare share the edge's
addresses and therefore per-IP limits. With it, let the origin accept connections
only from Cloudflare. See `crates/server/README.md`, "Client address and
Cloudflare".

## OAuth applications

Users sign in through GitHub, Google or any OpenID Connect provider
(`DIAGROVE_PROVIDER_OIDC_*`). List the ones in use in `DIAGROVE_PROVIDERS`. Create
one OAuth application per environment (a GitHub OAuth app has a single callback
URL). Callback URLs must match exactly:

| Provider | Callback URL | Settings |
|---|---|---|
| GitHub | `<public URL>/auth/github/callback` | `DIAGROVE_PROVIDER_GITHUB_CLIENT_ID`, `_CLIENT_SECRET` |
| Google | `<public URL>/auth/google/callback` | `DIAGROVE_PROVIDER_GOOGLE_CLIENT_ID`, `_CLIENT_SECRET` |

**GitHub.** Settings, Developer settings, OAuth Apps, New OAuth App. Set the
Homepage URL to the public URL and the callback URL from the table; leave device
flow off. Register, then generate a client secret.

**Google.** In the Google Cloud console (APIs and Services, Google Auth Platform):

1. Configure the consent screen: user type External, scopes `openid`, `email` and
   `profile` only. These are non-sensitive, so no verification review is needed.
2. In Testing status only listed test users can sign in. To open sign-in to
   everyone, publish the app. Publishing requires, on the Branding page, the
   application home page (the public URL), privacy policy and terms of service
   links, and the site's domain as an authorized domain.
3. Create a client of type Web application with the callback URL as an authorized
   redirect URI. No JavaScript origins are needed.

**Privacy policy and terms.** The pages under `crates/app/web/legal/`, served at
`/legal/privacy/` and `/legal/terms/`, describe one specific hosted instance.
Operators of other public instances must replace them with their own.

## Deploying on Coolify

`deploy/coolify/setup.sh` creates and updates, through the Coolify API, a project
named `diagrove` with two environments:

| Environment | Application | Follows | Signup |
|---|---|---|---|
| development | `diagrove-dev` | `main`, every push | `allowlist` |
| production | `diagrove-prod` | `prod`, moved only by a version tag | `open` |

It touches only resources named `diagrove*` and sends only settings that differ,
so a rerun with nothing changed changes nothing. It runs on macOS and needs `curl`,
`jq`, `openssl` and an authenticated `gh` CLI (it writes repository secrets and
variables).

| Required variable | Meaning |
|---|---|
| `COOLIFY_URL` | Base URL of the Coolify instance |
| `COOLIFY_TOKEN` | API token with read, write and deploy permissions (delete optional) |
| `COOLIFY_SERVER_UUID` | The Coolify server to deploy on |
| `COOLIFY_DESTINATION_UUID` | Its Docker network |
| `COOLIFY_GITHUB_APP_UUID` | The GitHub App Coolify clones the repository with |
| `DIAGROVE_DEV_URL`, `DIAGROVE_PROD_URL` | Public URLs of the two environments |

Optional: `DIAGROVE_REPO` (`owner/name`; set it for a fork),
`DIAGROVE_TRUSTED_PROXIES` (default `10.0.0.0/16,cloudflare`) and
`COOLIFY_SSH_HOST` (see below).

### Secrets

The script stores every secret in the macOS Keychain of the machine that runs it
and in Coolify, where secret values are locked; none is written to the repository.

| Keychain service | Accounts | Contents | Created by |
|---|---|---|---|
| `diagrove-basic-auth` | `dev`, `prod` | basic-auth password, user `diagrove` | script |
| `diagrove-stack` | `<env>-postgres`, `<env>-seaweedfs-access`, `<env>-seaweedfs-secret`, `<env>-valkey` | stack passwords | script |
| `diagrove-session-secret` | `dev`, `prod` | `DIAGROVE_SESSION_SECRET` | script |
| `diagrove-oauth` | `<env>-github-id`, `<env>-github-secret`, `<env>-google-id`, `<env>-google-secret` | OAuth clients | operator |
| `diagrove-admin-emails` | `dev`, `prod` | `DIAGROVE_ADMIN_EMAILS` | operator |
| `diagrove-signup-allow` | `dev` | `DIAGROVE_SIGNUP_ALLOW` | operator |

Add an operator item as below; the command prompts for the value, keeping it out
of the shell history. To replace one, delete it with `security
delete-generic-password -s <service> -a <account>`, add it again and rerun the
script. Stack passwords are sent to Coolify only when it has none yet; changing one
later is a manual step in Coolify (and, for Postgres, in the database).

```bash
security add-generic-password -s diagrove-oauth -a dev-github-id -l "Diagrove dev GitHub client id" -w
```

### Modes and commands

Each application is in one of three modes, read back from Coolify:

| Mode | Build | Access |
|---|---|---|
| `web` | Dockerfile, the static nginx image | Coolify's basic auth |
| `compose` | the full stack through `deploy/coolify/docker-compose.basic-auth.yml` | basic auth as a Traefik label |
| `public` | the full stack through `docker-compose.yml` | sign-in only |

`compose` keeps a new environment private while it is checked. Coolify applies its
own basic auth only to single-container applications, so that file extends the
four services unchanged and adds a basic-auth middleware label to `diagrove`.

| Command | Effect |
|---|---|
| `setup.sh` | Create or update everything, keeping each application's mode (new ones start in `web`) |
| `setup.sh --plan <env>` | Print the variables the stack would get, secrets hidden and missing Keychain items named; no changes |
| `setup.sh --switch <env>` | To `compose`: generate missing secrets, set variables, use the Docker Compose build pack, deploy |
| `setup.sh --public <env>` | To `public`: use `docker-compose.yml`, remove basic-auth variables, deploy |
| `setup.sh --rollback <env>` | To `web`: Dockerfile build pack with basic auth, deploy the static image |

Every run also sets the repository secrets `DIAGROVE_DEV_BASIC_AUTH` and
`DIAGROVE_PROD_BASIC_AUTH` and the variables `DIAGROVE_DEV_MODE` and
`DIAGROVE_PROD_MODE`.

### Bringing up an environment

1. Create the OAuth applications, add the operator Keychain items, and check that
   `setup.sh --plan dev` reports nothing missing.
2. Run `setup.sh --switch dev`. Coolify accepts the service's domain only after it
   has read the compose file from git, which its API cannot trigger: with
   `COOLIFY_SSH_HOST` set the script does this over SSH, otherwise it asks you to
   press "Reload Compose File" in Coolify and run it again.
3. After the deployment (the first build takes several minutes), run the smoke
   test in `compose` mode and sign in through each provider.
4. Run `setup.sh --public dev` to open the environment.

Do the same for `prod` once a release is on the `prod` branch. On each redeploy
Coolify runs `docker compose up -d`, so only `diagrove` is recreated; the data
services keep running. The stack has its own Docker network, which Coolify's proxy
joins; it is not on Coolify's shared network.

### Rollback

- From `public` to `compose`: `setup.sh --switch <env>`.
- From the stack to the static image: `setup.sh --rollback <env>`. Variables and
  volumes are kept, so switching again resumes with the same data. Stop any stack
  container left running in Coolify.
- To an earlier release: see "Release rollback".

## Releasing to production

1. Merge to `main`. Coolify deploys it to development, and `Deploy smoke (dev)`
   (`.github/workflows/deploy-smoke.yml`) waits for the commit and smoke-tests it.
2. Tag a commit on `main` on which CI has passed, and push the tag:

   ```bash
   git tag v1.2.3 <commit>
   ```

   ```bash
   git push origin v1.2.3
   ```

3. `Promote to prod` (`.github/workflows/promote.yml`) refuses unless the commit is
   on `main` with green CI, then moves the `prod` branch to it. Coolify deploys
   production from that branch, and the workflow waits for the commit and
   smoke-tests it.

Production rebuilds the commit, so its image is not byte-identical to the one that
ran on development.

### Release rollback

Run `Promote to prod` by hand (Actions, Run workflow) with an earlier tag as `ref`.
It moves `prod` back and Coolify rebuilds that commit, which takes a full build. If
the newer release added migrations, the older server may not start against the
database; restore a backup taken before the release.

## Smoke test

```text
deploy/smoke.sh <url> [expected-commit] [--wait SECONDS] [--mode web|compose|public]
```

The mode can also come from `SMOKE_MODE`. With an expected commit and `--wait`, it
polls `/version.json` until that commit is live. It then checks that:

- in `web` and `compose`, requests without credentials are refused (credentials
  come from `SMOKE_AUTH` as `user:password`); in `public`, the editor is served;
- `/healthz` answers (`ok` in `compose` and `public`, which requires the database);
- the editor, the viewer, their JavaScript and WebAssembly, and a sample diagram are
  served with the right content types;
- in `compose` and `public`, `GET /auth/providers` lists each id in
  `SMOKE_PROVIDERS` (default `github,google`) and `GET /api/me` answers 401.

```bash
deploy/smoke.sh https://diagrove.example.com --mode public
```

With `SMOKE_ORIGIN_IP` set, requests go straight to that address and the
certificate is checked against `SMOKE_ORIGIN_PIN` (`sha256//<base64>` of its
public key) instead of a CA chain. This lets CI bypass Cloudflare's bot check while
refusing any other server. One way to compute the pin:

```bash
openssl s_client -connect <origin-ip>:443 -servername diagrove.example.com </dev/null | openssl x509 -pubkey -noout | openssl pkey -pubin -outform der | openssl dgst -sha256 -binary | base64
```

### Repository variables and secrets

The deployment workflows are skipped when the URL variables are unset, for example
on forks.

| Name | Kind | Meaning |
|---|---|---|
| `DIAGROVE_DEV_URL` | variable | Development URL; enables `deploy-smoke.yml` |
| `DIAGROVE_PROD_URL` | variable | Production URL; enables `promote.yml` |
| `DIAGROVE_DEV_MODE`, `DIAGROVE_PROD_MODE` | variable | Each environment's mode, passed as `SMOKE_MODE`; set by `setup.sh` |
| `DIAGROVE_ORIGIN_PIN` | variable | Origin certificate pin (`SMOKE_ORIGIN_PIN`) |
| `DIAGROVE_DEV_VIEW_LINK` | variable | Optional view link the development browser check opens read-only |
| `DIAGROVE_ORIGIN_IP` | secret | Origin address (`SMOKE_ORIGIN_IP`); unset to test through the public URL |
| `DIAGROVE_DEV_BASIC_AUTH`, `DIAGROVE_PROD_BASIC_AUTH` | secret | `user:password` for `web` and `compose` modes; set by `setup.sh` |

In `public` mode the development workflow also runs a signed-out browser check
(`crates/app/browser-tests/deployed.mjs`): the editor loads, opens and edits a
sample, saves a download, and the sign-in menu lists the providers.
