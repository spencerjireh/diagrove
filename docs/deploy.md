# Deploying Diagrove on Coolify

This is the runbook for the maintainer's own deployment: two environments on a
Coolify server behind Cloudflare, a development one that follows `main` and a
production one that is moved by version tags. Examples use
`https://diagrove.example.com` (production) and `https://diagrove-dev.example.com`
(development).

If you want to run Diagrove yourself on any other host, you do not need this page.
Read these instead:

- [install.md](install.md): requirements, the Docker Compose stack, every setting,
  sign-in providers, reverse proxies, image storage, health endpoints.
- [upgrade.md](upgrade.md): versions, upgrading, rollback, backups and restore.
- [admin.md](admin.md): accounts, signup, quotas, rate limits, sharing, agent
  tokens, the audit log, logs and troubleshooting.

What follows covers only what is particular to Coolify and to the promotion
workflow in this repository. The stack itself is the same `docker-compose.yml`
described in [install.md](install.md#what-you-are-installing).

## What is particular to this deployment

- **Image variants.** `Dockerfile` has two variants, chosen by the build argument
  `DIAGROVE_IMAGE`: `server` (set by the compose file) and `web`, the default, an
  nginx image that serves only the static editor and viewer on port 80
  (`deploy/nginx.conf`). The `web` variant is used for an environment that has no
  server yet, and as a fallback.
- **Proxy and client addresses.** Coolify's Traefik proxy joins the stack's own
  Docker network and routes the domain to the `diagrove` service on port 8080;
  `docker-compose.override.yml` is not read, so nothing is published on the host.
  Cloudflare is in front of Traefik, so the environments run with

  ```text
  DIAGROVE_TRUSTED_PROXIES=10.0.0.0/16,cloudflare
  ```

  (`10.0.0.0/16` is the Docker address pool of the Coolify host). With the
  `cloudflare` entry, the origin should accept connections only from Cloudflare.
  How the server picks the client
  address is in
  [install.md](install.md#trusted-proxies-and-the-client-address) and
  `crates/server/README.md`, "Client address and Cloudflare".
- **Commit in `/version.json`.** Coolify passes `SOURCE_COMMIT` to the build; the
  deployment workflows wait for that commit to be live.
- **Backups.** Nothing here backs up the Coolify volumes. The interim procedure
  is the manual one in [upgrade.md](upgrade.md#backups).
- **Legal pages.** The pages under `crates/app/web/legal/`, served at
  `/legal/privacy/` and `/legal/terms/`, describe this hosted instance.

## OAuth applications

One OAuth application per provider and per environment (a GitHub OAuth app has a
single callback URL). The callback URLs and the GitHub steps are in
[install.md](install.md#signing-in). The client ids and secrets go into the
Keychain items listed under "Secrets" below.

The Google clients need more than the generic steps, because production is open
to anyone. In the Google Cloud console (APIs and Services, Google Auth Platform):

1. Configure the consent screen: user type External, scopes `openid`, `email` and
   `profile` only. These are non-sensitive, so no verification review is needed.
2. In Testing status only listed test users can sign in. To open sign-in to
   everyone, publish the app. Publishing requires, on the Branding page, the
   application home page (the public URL), privacy policy and terms of service
   links, and the site's domain as an authorized domain.
3. Create a client of type Web application with the callback URL as an authorized
   redirect URI. No JavaScript origins are needed.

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
the newer release added migrations, the older server will not start against the
database; restore a backup taken before the release
([upgrade.md](upgrade.md#rollback)).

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
