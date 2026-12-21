#!/usr/bin/env bash
# Smoke test for a deployed Diagrove environment (docs/deploy.md).
#
#   deploy/smoke.sh <base-url> [expected-commit] [--wait SECONDS] [--mode MODE]
#
# MODE (or SMOKE_MODE) is the environment's mode (deploy/coolify/setup.sh):
#   web      (default) the static nginx image behind Coolify's basic auth
#   compose  the compose stack with diagrove-server, still behind basic auth
#   public   the compose stack, no basic auth (after DP-10)
# With basic auth the credential is read as user:password from SMOKE_AUTH (never
# pass it on the command line).
#
# SMOKE_ORIGIN_IP, when set, sends every request straight to that server instead
# of through Cloudflare, whose bot check answers GitHub's runners with a 403
# challenge page. The server's certificate is then checked by its public key
# (SMOKE_ORIGIN_PIN, sha256//base64 of the key), because it is issued by
# Cloudflare's origin CA, which no system trusts. With an expected commit and --wait, polls /version.json
# until the deployment reports that commit, then checks:
#   - web and compose: the site refuses requests without credentials (basic auth
#     is on); public: the editor is served without credentials
#   - /healthz answers (compose and public: "ok", which diagrove-server only says
#     when its database answers)
#   - the editor page, its JavaScript and WebAssembly are served, with the right
#     content type, and the WebAssembly starts with the wasm magic number
#   - the viewer at /viewer/ is served the same way
#   - a bundled sample diagram is served
#   - compose and public: GET /auth/providers lists the sign-in providers (each
#     id in SMOKE_PROVIDERS, default "github,google"), and GET /api/me answers 401
#     signed out
# Exits non-zero on the first failed check.
set -euo pipefail

usage="usage: deploy/smoke.sh <base-url> [expected-commit] [--wait SECONDS] [--mode web|compose|public]"
mode="${SMOKE_MODE:-web}" wait=0 positional=()
while [ $# -gt 0 ]; do
  case "$1" in
    --mode) mode="${2:?--mode needs web, compose or public}"; shift ;;
    --wait) wait="${2:?--wait needs seconds}"; shift ;;
    -*) echo "$usage" >&2; exit 2 ;;
    *) positional+=("$1") ;;
  esac
  shift
done
[ -n "$mode" ] || mode=web
case "$mode" in
  web) server=0 basic=1 ;;
  compose) server=1 basic=1 ;;
  public) server=1 basic=0 ;;
  *) echo "$usage" >&2; exit 2 ;;
esac
base="${positional[0]:?$usage}"
base="${base%/}"
expected="${positional[1]:-}"
if [ "$basic" = 1 ]; then : "${SMOKE_AUTH:?set SMOKE_AUTH to user:password}"; else SMOKE_AUTH=""; fi
echo "mode $mode"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cfg="$tmp/curl.cfg"
plain="$tmp/plain.cfg"
: >"$plain"
if [ -n "${SMOKE_ORIGIN_IP:-}" ]; then
  : "${SMOKE_ORIGIN_PIN:?SMOKE_ORIGIN_IP needs SMOKE_ORIGIN_PIN}"
  host="${base#*://}"; host="${host%%/*}"
  {
    printf 'resolve = "%s:443:%s"\n' "$host" "$SMOKE_ORIGIN_IP"
    # The chain is not checked; the pinned key is, so a different server fails.
    printf 'insecure\n'
    printf 'pinnedpubkey = "%s"\n' "$SMOKE_ORIGIN_PIN"
  } >"$plain"
  echo "requests go to $SMOKE_ORIGIN_IP directly, certificate pinned"
fi
# Credentials go through a config file so they never show in the process list.
{ cat "$plain"; [ -z "$SMOKE_AUTH" ] || printf 'user = "%s"\n' "$SMOKE_AUTH"; } >"$cfg"

fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "ok   $*"; }

get() { # path outfile -> prints "code content-type"
  curl -sS -K "$cfg" --max-time 60 -o "$2" -w '%{http_code} %{content_type}' "$base$1"
}

# 1. Wait for the expected commit.
if [ -n "$expected" ]; then
  deadline=$(( $(date +%s) + wait ))
  while :; do
    status="$(curl -sS -K "$cfg" --max-time 20 -o "$tmp/v" -w '%{http_code} %{content_type}' \
      "$base/version.json" 2>"$tmp/verr" || true)"
    commit="$(sed -n 's/.*"commit":"\([^"]*\)".*/\1/p' "$tmp/v" 2>/dev/null || true)"
    if [ "$commit" = "$expected" ]; then ok "version.json reports $expected"; break; fi
    # Say why there is no commit: HTTP status, content type, and the start of any
    # non-JSON body (for example an access challenge from a proxy in front).
    why="HTTP ${status:-none}"
    if [ -z "$commit" ] && [ -s "$tmp/v" ]; then
      why="$why, body: $(head -c 120 "$tmp/v" | tr -d '\r' | tr '\n' ' ')"
    fi
    [ -s "$tmp/verr" ] && why="$why, curl: $(head -c 160 "$tmp/verr" | tr '\n' ' ')"
    if [ "$(date +%s)" -ge "$deadline" ]; then
      fail "version.json reports '${commit:-nothing}' ($why), expected $expected"
    fi
    echo "waiting: deployed commit is '${commit:-nothing}' ($why)"
    sleep 30
  done
fi

# 2. Basic auth: enforced on the static image, gone once the server runs.
code="$(curl -sS -K "$plain" --max-time 20 -o /dev/null -w '%{http_code}' "$base/")"
if [ "$basic" = 0 ]; then
  [ "$code" = "200" ] || fail "request without credentials returned $code, expected 200 (no basic auth)"
  ok "editor served without credentials (200)"
else
  [ "$code" = "401" ] || fail "request without credentials returned $code, expected 401"
  ok "unauthenticated request refused (401)"
fi

# 3. Health. diagrove-server answers 200 "ok" only when its database answers.
read -r code _ <<<"$(get /healthz "$tmp/h")"
if [ "$server" = 1 ]; then
  [ "$code" = "200" ] || fail "/healthz returned $code (503 means the database does not answer)"
  [ "$(tr -d '[:space:]' <"$tmp/h")" = "ok" ] || fail "/healthz said '$(head -c 80 "$tmp/h")', expected ok"
  ok "/healthz (database answers)"
else
  [ "$code" = "200" ] || fail "/healthz returned $code"
  ok "/healthz"
fi

check_page() { # path marker
  local code ctype
  read -r code ctype <<<"$(get "$1" "$tmp/page")"
  [ "$code" = "200" ] || fail "$1 returned $code"
  case "$ctype" in text/html*) ;; *) fail "$1 content type $ctype" ;; esac
  grep -q "$2" "$tmp/page" || fail "$1 does not reference $2"
  ok "$1 (references $2)"
}

check_asset() { # path expected-type min-bytes
  local code ctype size
  read -r code ctype <<<"$(get "$1" "$tmp/asset")"
  [ "$code" = "200" ] || fail "$1 returned $code"
  case "$ctype" in
    "$2"*) ;;
    # nginx says application/javascript, diagrove-server text/javascript (RFC 9239).
    text/javascript*) [ "$2" = "application/javascript" ] || fail "$1 content type $ctype, expected $2" ;;
    *) fail "$1 content type $ctype, expected $2" ;;
  esac
  size="$(wc -c <"$tmp/asset" | tr -d ' ')"
  [ "$size" -ge "$3" ] || fail "$1 is $size bytes, expected at least $3"
  if [ "$2" = "application/wasm" ]; then
    [ "$(head -c 4 "$tmp/asset" | od -An -tx1 | tr -d ' \n')" = "0061736d" ] ||
      fail "$1 is not WebAssembly"
  fi
  ok "$1 ($ctype, $size bytes)"
}

# 4. Editor.
check_page / boot.js
check_asset /boot.js "application/javascript" 100
check_asset /pkg/diagrove_app.js "application/javascript" 10000
check_asset /pkg/diagrove_app_bg.wasm "application/wasm" 1000000

# 5. Viewer.
check_page /viewer/ viewer.js
check_asset /viewer/viewer.js "application/javascript" 100
check_asset /viewer/pkg/diagrove_web.js "application/javascript" 1000
check_asset /viewer/pkg/diagrove_web_bg.wasm "application/wasm" 1000000

# 6. A sample diagram the editor can open with ?file=samples/<name>.drawio.
check_asset /samples/architecture-web-service.drawio "" 100
grep -q "<mxfile" "$tmp/asset" || fail "sample is not a .drawio file"
ok "sample diagram is a .drawio file"

# 7. Sign-in and the API, on the server only.
if [ "$server" = 1 ]; then
  read -r code ctype <<<"$(get /auth/providers "$tmp/p")"
  [ "$code" = "200" ] || fail "/auth/providers returned $code"
  case "$ctype" in application/json*) ;; *) fail "/auth/providers content type $ctype" ;; esac
  ids="$(jq -r 'if type == "array" then [.[].id] | join(",") else error("not a list") end' "$tmp/p")" ||
    fail "/auth/providers is not a list of providers"
  IFS=, read -r -a want <<<"${SMOKE_PROVIDERS:-github,google}"
  for id in "${want[@]}"; do
    grep -qx "$id" <<<"${ids//,/$'\n'}" || fail "/auth/providers lists '$ids', missing $id"
  done
  ok "/auth/providers ($ids)"

  read -r code _ <<<"$(get /api/me "$tmp/me")"
  [ "$code" = "401" ] || fail "/api/me signed out returned $code, expected 401"
  ok "/api/me signed out (401)"
fi

echo "smoke test passed: $base"
