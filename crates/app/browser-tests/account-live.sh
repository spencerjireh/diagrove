#!/usr/bin/env bash
# Runs account-live.mjs against a fresh local diagrove-server: its own Postgres 17
# container, four fake OIDC providers (examples/fake_provider.rs of the server,
# one fixed person each), the editor from dist-editor/, then the browser checks.
#
#   scripts/build-app.sh
#   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
#     crates/app/browser-tests/account-live.sh [--renderer webgpu|webgl2] [--out DIR]
#
# Set CHROMIUM to a Chromium binary if Playwright's own is not installed. The
# container (diagrove-account-live-pg on 127.0.0.1:55440) and the processes it
# starts are removed at the end. Ports: server 8090, providers 9021 to 9024.
set -euo pipefail
cd "$(dirname "$0")/../../.."

pg=diagrove-account-live-pg
pg_port=55440
port=8090
work="$(mktemp -d)"
# A password for this run's throwaway database only, made fresh each time.
pg_password="$(openssl rand -hex 16)"
pids=()
cleanup() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  docker rm -f "$pg" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

[ -f dist-editor/index.html ] || { echo "build the editor first: scripts/build-app.sh" >&2; exit 1; }
cargo build -q -p diagrove-server --bin diagrove-server --example fake_provider

docker rm -f "$pg" >/dev/null 2>&1 || true
docker run -d --name "$pg" -e POSTGRES_USER=diagrove -e POSTGRES_PASSWORD="$pg_password" \
  -p "127.0.0.1:$pg_port:5432" postgres:17 >/dev/null
for _ in $(seq 60); do docker exec "$pg" pg_isready -U diagrove >/dev/null 2>&1 && break; sleep 1; done
sleep 2

people=(ann bob cat dan)
env_providers=()
for i in "${!people[@]}"; do
  id="${people[$i]}"
  ID="$(echo "$id" | tr '[:lower:]' '[:upper:]')"
  provider_port=$((9021 + i))
  FAKE_PROVIDER_ADDR="127.0.0.1:$provider_port" FAKE_PROVIDER_EMAIL="$id@example.com" \
    target/debug/examples/fake_provider >"$work/provider-$id.log" 2>&1 &
  pids+=($!)
  name="$(echo "${id:0:1}" | tr '[:lower:]' '[:upper:]')${id:1} (fake)"
  env_providers+=(
    "DIAGROVE_PROVIDER_${ID}_KIND=oidc"
    "DIAGROVE_PROVIDER_${ID}_ISSUER=http://127.0.0.1:$provider_port"
    "DIAGROVE_PROVIDER_${ID}_CLIENT_ID=diagrove-local"
    "DIAGROVE_PROVIDER_${ID}_CLIENT_SECRET=unused-locally"
    "DIAGROVE_PROVIDER_${ID}_NAME=$name"
  )
done
sleep 1

env DIAGROVE_PUBLIC_URL="http://localhost:$port" DIAGROVE_LISTEN="127.0.0.1:$port" \
  DIAGROVE_DATABASE_URL="postgres://diagrove:$pg_password@127.0.0.1:$pg_port/postgres" \
  DIAGROVE_DATA_DIR="$work/data" DIAGROVE_STATIC_DIR="$PWD/dist-editor" \
  DIAGROVE_SESSION_SECRET="$(openssl rand -base64 32)" DIAGROVE_SIGNUP=open \
  DIAGROVE_ADMIN_EMAILS=ann@example.com DIAGROVE_PROVIDERS="$(IFS=,; echo "${people[*]}")" \
  "${env_providers[@]}" DIAGROVE_TEST_CLOCK=1 \
  target/debug/diagrove-server >"$work/server.log" 2>&1 &
pids+=($!)
for _ in $(seq 60); do curl -sf "http://localhost:$port/healthz" >/dev/null && break; sleep 1; done
curl -sf "http://localhost:$port/healthz" >/dev/null || { cat "$work/server.log" >&2; exit 1; }

status=0
node crates/app/browser-tests/account-live.mjs --server "http://localhost:$port" \
  --people ann:ann@example.com,bob:bob@example.com,cat:cat@example.com,dan:dan@example.com "$@" || status=$?
if grep -E ' (WARN|ERROR) ' "$work/server.log" | grep -v TEST_CLOCK; then
  echo "server warnings or errors above" >&2
fi
exit "$status"
