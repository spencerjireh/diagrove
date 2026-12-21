#!/usr/bin/env bash
# Creates or updates Diagrove's Coolify project, its two environments and their
# applications through the Coolify REST API (docs/deploy.md). Idempotent: run it
# again after changing a setting below and it updates the existing resources; a
# second run with nothing changed changes nothing.
#
#   COOLIFY_URL=https://coolify.example.com COOLIFY_TOKEN=... deploy/coolify/setup.sh
#   ... deploy/coolify/setup.sh --plan dev      # print the stack's settings, no changes
#   ... deploy/coolify/setup.sh --switch dev    # run the compose stack, basic auth kept
#   ... deploy/coolify/setup.sh --public dev    # DP-10: drop basic auth, sign-in only
#   ... deploy/coolify/setup.sh --rollback dev  # back to the static nginx image
#
# Each application is in one of three modes, read back from the application:
#   web      Dockerfile build, the static nginx image, Coolify's basic auth
#   compose  Docker Compose build of the whole stack (docker-compose.yml: server,
#            Postgres, SeaweedFS, Valkey) through
#            deploy/coolify/docker-compose.basic-auth.yml, basic auth on
#   public   the same stack through docker-compose.yml, no basic auth
# A plain run keeps each application in its mode; --switch, --public and
# --rollback move one environment and deploy it.
#
# Touches only resources named diagrove*. Never prints the token, passwords or
# secrets. Secrets live in the macOS Keychain of the machine that runs it:
#   diagrove-basic-auth      dev, prod   basic-auth password, user diagrove (generated)
#   diagrove-stack           <env>-postgres, <env>-seaweedfs-access,
#                           <env>-seaweedfs-secret, <env>-valkey   (generated)
#   diagrove-session-secret  dev, prod   DIAGROVE_SESSION_SECRET (generated)
#   diagrove-oauth           <env>-github-id, <env>-github-secret,
#                           <env>-google-id, <env>-google-secret   (the operator)
#   diagrove-admin-emails    dev, prod   DIAGROVE_ADMIN_EMAILS (the operator)
#   diagrove-signup-allow    dev         DIAGROVE_SIGNUP_ALLOW (the operator)
# Every run copies the basic-auth passwords into the GitHub repository secrets the
# smoke tests read (DIAGROVE_DEV_BASIC_AUTH, DIAGROVE_PROD_BASIC_AUTH, as
# user:password), and sets the repository variables DIAGROVE_DEV_MODE and
# DIAGROVE_PROD_MODE to the environment's mode, which the smoke workflows pass on
# to deploy/smoke.sh.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${COOLIFY_URL:?set COOLIFY_URL}"
: "${COOLIFY_TOKEN:?set COOLIFY_TOKEN}"

action=apply target=""
case "${1:-}" in
  "") ;;
  --plan | --switch | --public | --rollback)
    action="${1#--}"; target="${2:?$1 needs an environment}" ;;
  *) echo "usage: $0 [--plan|--switch|--public|--rollback dev|prod]" >&2; exit 2 ;;
esac

REPO="${DIAGROVE_REPO:-spencerjireh/diagrove}"
SERVER_UUID="${COOLIFY_SERVER_UUID:?set COOLIFY_SERVER_UUID (the Coolify server to deploy on)}"
DEST_UUID="${COOLIFY_DESTINATION_UUID:?set COOLIFY_DESTINATION_UUID (its Docker network)}"
GH_APP_UUID="${COOLIFY_GITHUB_APP_UUID:?set COOLIFY_GITHUB_APP_UUID (the GitHub App Coolify clones with)}"
DEV_URL="${DIAGROVE_DEV_URL:?set DIAGROVE_DEV_URL, e.g. https://diagrove-dev.example.com}"
PROD_URL="${DIAGROVE_PROD_URL:?set DIAGROVE_PROD_URL, e.g. https://diagrove.example.com}"
PROJECT=diagrove
AUTH_USER=diagrove
COMPOSE_PUBLIC=/docker-compose.yml
COMPOSE_BASIC_AUTH=/deploy/coolify/docker-compose.basic-auth.yml
# Addresses whose X-Forwarded-* headers the server believes. On Coolify the stack
# has its own Docker network, which only its containers and Coolify's proxy join,
# and nothing is published on the host, so every peer inside Docker's address pool
# is the stack or the proxy (docs/deploy.md, "Behind a reverse proxy or Cloudflare").
TRUSTED_PROXIES="${DIAGROVE_TRUSTED_PROXIES:-10.0.0.0/16,cloudflare}"

#     key   env          app name      branch domain                                signup
ENVS=(
  "dev  development  diagrove-dev   main   $DEV_URL  allowlist"
  "prod production   diagrove-prod  prod   $PROD_URL  open"
)
# A throwaway environment for trying the stack on Coolify, as a row like the ones
# above; never used for the two environments above.
if [ -n "${DIAGROVE_EXTRA_ENV:-}" ]; then ENVS+=("$DIAGROVE_EXTRA_ENV"); fi
if [ -n "$target" ] && ! printf '%s\n' "${ENVS[@]}" | grep -q "^$target "; then
  echo "unknown environment $target" >&2; exit 2
fi

api() { # method path [json]
  local m="$1" p="$2" d="${3:-}" out code
  out="$(curl -sS -X "$m" "${COOLIFY_URL%/}/api/v1${p}" \
    -H "Authorization: Bearer ${COOLIFY_TOKEN}" -H "Accept: application/json" \
    ${d:+-H "Content-Type: application/json" --data-binary @-} -w '\n%{http_code}' <<<"$d")"
  code="${out##*$'\n'}"; out="${out%$'\n'*}"
  if [ "${code:0:1}" != "2" ]; then
    # Error bodies can echo submitted values; show only the message and field names.
    echo "$m $p -> $code: $(jq -r '[.message? // "(no message)", ((.errors? // {}) | keys | join(", "))] | join(" ")' \
      <<<"$out" 2>/dev/null || echo '(unreadable)')" >&2
    exit 1
  fi
  printf '%s' "$out"
}

say() { echo "$*" >&2; }
die() { say "$*"; exit 1; }

keychain() { # service account -> value, or nothing
  security find-generic-password -s "$1" -a "$2" -w 2>/dev/null || true
}

generated() { # service account label kind -> value (generated and stored if missing)
  local v
  v="$(keychain "$1" "$2")"
  if [ -z "$v" ] && [ "$action" = plan ]; then printf '<generated at the switch>'; return; fi
  if [ -z "$v" ]; then
    case "$4" in
      base64) v="$(openssl rand -base64 48 | tr -d '\n')" ;;
      *) v="$(LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 32)" ;;
    esac
    security add-generic-password -s "$1" -a "$2" -w "$v" -l "$3"
    say "generated a new value; stored in the Keychain ($1 / $2)"
  fi
  printf '%s' "$v"
}

required() { # service account -> value, or fail naming the missing item
  local v
  v="$(keychain "$1" "$2")"
  if [ -z "$v" ] && [ "$action" = plan ]; then printf '<missing: Keychain %s / %s>' "$1" "$2"; return; fi
  [ -n "$v" ] || { say "missing Keychain item $1 / $2 (docs/deploy.md, DP-9)"; exit 1; }
  printf '%s' "$v"
}

# The variables docker-compose.yml reads, as a Coolify bulk-env payload. All are
# run time only (none is a build argument); secrets are locked, which hides them
# in Coolify's UI and API.
stack_envs() { # key domain signup mode current-auth-users
  local key="$1" domain="$2" signup="$3" mode="$4" users="$5"
  local pg s3a s3s vk secret admins allow gh_id gh_secret g_id g_secret pw salt
  pg="$(generated diagrove-stack "$key-postgres" "Diagrove $key Postgres password" alnum)"
  s3a="$(generated diagrove-stack "$key-seaweedfs-access" "Diagrove $key SeaweedFS access key" alnum)"
  s3s="$(generated diagrove-stack "$key-seaweedfs-secret" "Diagrove $key SeaweedFS secret key" alnum)"
  vk="$(generated diagrove-stack "$key-valkey" "Diagrove $key Valkey password" alnum)"
  secret="$(generated diagrove-session-secret "$key" "Diagrove $key session secret" base64)"
  admins="$(required diagrove-admin-emails "$key")"
  gh_id="$(required diagrove-oauth "$key-github-id")"
  gh_secret="$(required diagrove-oauth "$key-github-secret")"
  g_id="$(required diagrove-oauth "$key-google-id")"
  g_secret="$(required diagrove-oauth "$key-google-secret")"
  allow=""
  if [ "$signup" = allowlist ]; then allow="$(required diagrove-signup-allow "$key")"; fi
  # Basic auth for the compose mode: an htpasswd line. Kept when the current
  # value still matches the password, so a rerun changes nothing.
  if [ "$mode" = compose ] && [ "$action" != plan ]; then
    pw="$(generated diagrove-basic-auth "$key" "Diagrove $key basic auth (user $AUTH_USER)" alnum)"
    # shellcheck disable=SC2016
    salt="$(sed -n 's/^[^:]*:\$apr1\$\([^$]*\)\$.*/\1/p' <<<"$users")"
    if [ -z "$salt" ] || [ "$users" != "$AUTH_USER:$(openssl passwd -apr1 -salt "$salt" "$pw")" ]; then
      users="$AUTH_USER:$(openssl passwd -apr1 "$pw")"
    fi
  fi
  jq -n --arg mode "$mode" --arg key "$key" \
    --arg url "$domain" --arg pg "$pg" --arg s3a "$s3a" --arg s3s "$s3s" --arg vk "$vk" \
    --arg secret "$secret" --arg admins "$admins" --arg signup "$signup" --arg allow "$allow" \
    --arg proxies "$TRUSTED_PROXIES" --arg users "$users" \
    --arg gh_id "$gh_id" --arg gh_secret "$gh_secret" --arg g_id "$g_id" --arg g_secret "$g_secret" '
    def plain($k; $v): {key: $k, value: $v, is_literal: true, is_buildtime: false, is_runtime: true};
    def secret($k; $v): plain($k; $v) + {is_shown_once: true};
    {data: ([
      secret("POSTGRES_PASSWORD"; $pg),
      secret("SEAWEEDFS_ACCESS_KEY"; $s3a),
      secret("SEAWEEDFS_SECRET_KEY"; $s3s),
      secret("VALKEY_PASSWORD"; $vk),
      secret("DIAGROVE_SESSION_SECRET"; $secret),
      plain("DIAGROVE_PUBLIC_URL"; $url),
      plain("DIAGROVE_ADMIN_EMAILS"; $admins),
      plain("DIAGROVE_SIGNUP"; $signup),
      plain("DIAGROVE_SIGNUP_ALLOW"; $allow),
      plain("DIAGROVE_PUBLIC_LINKS"; "true"),
      plain("DIAGROVE_PROVIDERS"; "github,google"),
      plain("DIAGROVE_PROVIDER_GITHUB_CLIENT_ID"; $gh_id),
      secret("DIAGROVE_PROVIDER_GITHUB_CLIENT_SECRET"; $gh_secret),
      plain("DIAGROVE_PROVIDER_GOOGLE_CLIENT_ID"; $g_id),
      secret("DIAGROVE_PROVIDER_GOOGLE_CLIENT_SECRET"; $g_secret),
      plain("DIAGROVE_TRUSTED_PROXIES"; $proxies)
    ] + (if $mode == "compose" then [
      plain("DIAGROVE_BASIC_AUTH_NAME"; "diagrove-\($key)-basic-auth"),
      plain("DIAGROVE_BASIC_AUTH_USERS"; $users)
    ] else [] end))}'
}

# 1. Project.
project="$(api GET /projects | jq -r --arg n "$PROJECT" '.[] | select(.name == $n) | .uuid')"
if [ -z "$project" ]; then
  [ "$action" = apply ] || { say "project $PROJECT does not exist; run without arguments first"; exit 1; }
  project="$(api POST /projects "$(jq -n --arg n "$PROJECT" \
    '{name: $n, description: "Diagrove diagram editor - dev follows main, prod follows the prod branch"}')" |
    jq -r .uuid)"
  say "project $PROJECT created ($project)"
else
  say "project $PROJECT exists ($project)"
fi

existing_envs="$(api GET "/projects/$project/environments" | jq -r '.[].name')"
apps="$(api GET /applications)"

for row in "${ENVS[@]}"; do
  read -r key env name branch domain signup <<<"$row"
  if [ -n "$target" ] && [ "$key" != "$target" ]; then continue; fi

  # 2. Environment.
  if ! grep -qx "$env" <<<"$existing_envs"; then
    api POST "/projects/$project/environments" "$(jq -n --arg n "$env" '{name: $n}')" >/dev/null
    say "environment $env created"
  fi

  # 3. Application, created in the web mode.
  app="$(jq -r --arg n "$name" '.[] | select(.name == $n) | .uuid' <<<"$apps")"
  if [ -z "$app" ]; then
    [ "$action" = apply ] || { say "application $name does not exist; run without arguments first"; exit 1; }
    create="$(jq -n --arg p "$project" --arg e "$env" --arg s "$SERVER_UUID" --arg d "$DEST_UUID" \
      --arg g "$GH_APP_UUID" --arg repo "$REPO" --arg b "$branch" --arg n "$name" '{
        project_uuid: $p, environment_name: $e, server_uuid: $s, destination_uuid: $d,
        github_app_uuid: $g, git_repository: $repo, git_branch: $b,
        name: $n, description: "Diagrove web (\($e))",
        build_pack: "dockerfile", ports_exposes: "80", instant_deploy: false
      }')"
    app="$(api POST /applications/private-github-app "$create" | jq -r .uuid)"
    say "application $name created ($app)"
  else
    say "application $name exists ($app)"
  fi
  current="$(api GET "/applications/$app" | jq '. + (.settings // {})')"

  mode="$(jq -r --arg pub "$COMPOSE_PUBLIC" 'if .build_pack != "dockercompose" then "web"
    elif .docker_compose_location == $pub then "public" else "compose" end' <<<"$current")"
  case "$action" in switch) mode=compose ;; public) mode=public ;; rollback) mode=web ;; esac

  if [ "$action" = plan ]; then
    [ "$mode" = web ] && mode=compose
    say "stack settings for $name in the $mode mode (secret values hidden):"
    stack_envs "$key" "$domain" "$signup" "$mode" "" |
      jq -r '.data[] | "  \(.key)=\(if .is_shown_once and (.value | startswith("<") | not)
        then "<secret>" else .value end)"' >&2
    printf '%s=%s\n' "$name" "$app"
    continue
  fi

  if [ "$mode" != web ]; then
    if [ "$action" = switch ] || [ "$action" = public ]; then
      gh api "repos/$REPO/contents/crates/server/Cargo.toml?ref=$branch" --silent 2>/dev/null || {
        say "branch $branch has no crates/server yet; merge the server (and for prod, promote it) first"
        exit 1
      }
    fi
    envs="$(api GET "/applications/$app/envs")"
    users="$(jq -r '[.[] | select(.key == "DIAGROVE_BASIC_AUTH_USERS" and (.is_preview | not)) | .value][0] // ""' <<<"$envs")"
    payload="$(stack_envs "$key" "$domain" "$signup" "$mode" "$users")"
    # Only what differs. Locked values cannot be read back, so a locked one is
    # sent only when it is missing; the Keychain is its source of truth.
    changed="$(jq -c --argjson have "$envs" '.data |= map(. as $w | select(
      ([$have[] | select(.key == $w.key and (.is_preview | not))][0]) as $h |
      $h == null or (($w.is_shown_once | not) and $h.value != $w.value)))' <<<"$payload")"
    if [ "$(jq '.data | length' <<<"$changed")" -gt 0 ]; then
      api PATCH "/applications/$app/envs/bulk" "$changed" >/dev/null
      say "application $name: $(jq -r '[.data[].key] | join(", ")' <<<"$changed") set"
    fi
    if [ "$mode" = public ]; then
      for gone in DIAGROVE_BASIC_AUTH_NAME DIAGROVE_BASIC_AUTH_USERS; do
        uuid="$(jq -r --arg k "$gone" '[.[] | select(.key == $k) | .uuid][0] // ""' <<<"$envs")"
        if [ -n "$uuid" ]; then
          # Unused in this mode, so a token without the delete right leaves it.
          if (api DELETE "/applications/$app/envs/$uuid") >/dev/null 2>&1; then
            say "application $name: $gone removed"
          else
            say "application $name: $gone left in place (unused; the token cannot delete)"
          fi
        fi
      done
    fi
  fi

  pw="$(generated diagrove-basic-auth "$key" "Diagrove $key basic auth (user $AUTH_USER)" alnum)"

  # Settings for each mode (jq filters, not shell).
  if [ "$mode" = web ]; then
    settings="$(jq -n --arg domain "$domain" --arg user "$AUTH_USER" --arg pw "$pw" '{
      build_pack: "dockerfile", domains: $domain, dockerfile_location: "/Dockerfile",
      base_directory: "/", ports_exposes: "80", is_auto_deploy_enabled: true,
      is_force_https_enabled: true, health_check_enabled: true, health_check_path: "/healthz",
      health_check_port: "80", limits_memory: "256m", limits_cpus: "0.5",
      is_http_basic_auth_enabled: true, http_basic_auth_username: $user,
      http_basic_auth_password: $pw, include_source_commit_in_build: true
    }')"
  else
    loc="$COMPOSE_BASIC_AUTH"; [ "$mode" = public ] && loc="$COMPOSE_PUBLIC"
    settings="$(jq -n --arg domain "$domain" --arg loc "$loc" '{
      build_pack: "dockercompose", docker_compose_location: $loc, base_directory: "/",
      docker_compose_domains: [{name: "diagrove", domain: $domain}],
      is_auto_deploy_enabled: true, is_force_https_enabled: true,
      is_container_label_escape_enabled: false, include_source_commit_in_build: true
    }')"
  fi
  # Send only settings that differ from the application's, so a rerun is a no-op.
  # The basic-auth password cannot be read back; it is sent on a rollback and
  # whenever the mode changes.
  delta="$(jq -c --argjson have "$current" --arg action "$action" 'with_entries(select(
      .key as $k | .value as $v |
      if $k == "http_basic_auth_password" then $action == "rollback" or $have.build_pack != "dockerfile"
      elif $k == "docker_compose_domains" then
        ((($have.docker_compose_domains // "{}") | tostring) | contains($v[0].domain) | not)
        or $have.build_pack != "dockercompose"
      elif $k == "domains" then ($have.fqdn // "") != $v or $have.build_pack != "dockerfile"
      else ($have[$k] | tostring) != ($v | tostring) end))' <<<"$settings")"
  # Coolify accepts docker_compose_domains only once it has read the compose file
  # from git (docker_compose_raw), and its API cannot trigger that read. So a
  # switch to compose goes in three steps: build pack and location, then the
  # compose file is loaded (over SSH, or by "Reload Compose File" in Coolify),
  # then the domain.
  if jq -e 'has("docker_compose_domains")' <<<"$delta" >/dev/null \
      && [ -z "$(jq -r '.docker_compose_raw // ""' <<<"$current")" ]; then
    first="$(jq -c 'del(.docker_compose_domains)' <<<"$delta")"
    if [ "$first" != "{}" ]; then
      api PATCH "/applications/$app" "$first" >/dev/null
      say "application $name: $(jq -r 'keys | map(select(. != "http_basic_auth_password")) | join(", ")' <<<"$first") updated"
    fi
    if [ -n "${COOLIFY_SSH_HOST:-}" ]; then
      # Only reads this application's compose file from its git branch.
      ssh -o BatchMode=yes "$COOLIFY_SSH_HOST" "docker exec coolify php artisan tinker --execute='\$a = App\\Models\\Application::where(\"uuid\", \"$app\")->firstOrFail(); \$r = \$a->loadComposeFile(); echo is_null(\$r[\"parsedServices\"] ?? null) ? \"failed\" : \"loaded\";'" \
        | grep -q loaded || die "application $name: Coolify could not load $loc from branch $branch"
      say "application $name: compose file loaded from branch $branch"
    else
      die "application $name: in Coolify, open $name and press \"Reload Compose File\" (or set COOLIFY_SSH_HOST), then run this again"
    fi
    delta="$(jq -c '{docker_compose_domains}' <<<"$delta")"
  fi
  if [ "$delta" != "{}" ]; then
    api PATCH "/applications/$app" "$delta" >/dev/null
    say "application $name: $(jq -r 'keys | map(select(. != "http_basic_auth_password")) | join(", ")' <<<"$delta") updated"
  fi
  case "$mode" in
    web) say "application $name: $domain, branch $branch, static image, basic auth on" ;;
    compose) say "application $name: $domain, branch $branch, compose stack, basic auth on" ;;
    public) say "application $name: $domain, branch $branch, compose stack, no basic auth" ;;
  esac

  # 4. GitHub secret and variable for the smoke test (the configured environments only).
  if [ "$key" = dev ] || [ "$key" = prod ]; then
    upper="$(tr '[:lower:]' '[:upper:]' <<<"$key")"
    printf '%s:%s' "$AUTH_USER" "$pw" | gh secret set "DIAGROVE_${upper}_BASIC_AUTH" --repo "$REPO" >/dev/null
    if [ "$(gh variable get "DIAGROVE_${upper}_MODE" --repo "$REPO" 2>/dev/null || true)" != "$mode" ]; then
      gh variable set "DIAGROVE_${upper}_MODE" --repo "$REPO" --body "$mode" >/dev/null
      say "GitHub variable DIAGROVE_${upper}_MODE set to $mode"
    fi
  fi

  if [ "$action" = switch ] || [ "$action" = public ] || [ "$action" = rollback ]; then
    api POST "/deploy?uuid=$app&force=false" >/dev/null
    say "deployment of $name queued; follow it in Coolify, then run deploy/smoke.sh --mode $mode"
  fi

  printf '%s=%s\n' "$name" "$app"
done
