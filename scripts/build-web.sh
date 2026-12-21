#!/usr/bin/env bash
# Builds the browser viewer into dist/ (gitignored): the static page from web/ plus
# the diagrove-web crate compiled to WebAssembly with its JavaScript bindings.
#
#   scripts/build-web.sh          build
#   scripts/build-web.sh --serve  build, then serve dist/ on http://localhost:8017
#
# Needs the wasm32-unknown-unknown target (rustup target add wasm32-unknown-unknown).
# The wasm-bindgen CLI must match the wasm-bindgen crate version exactly, so the
# script reads that version from Cargo.lock and, if no matching CLI is on PATH,
# installs one into target/web-tools/ (nothing is installed outside the repository).
set -euo pipefail
cd "$(dirname "$0")/.."

out=dist
port="${DIAGROVE_WEB_PORT:-8017}"

version="$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/[^0-9.]/, ""); print; exit }' Cargo.lock)"
if [ -z "$version" ]; then
  echo "cannot find the wasm-bindgen version in Cargo.lock" >&2
  exit 1
fi

bindgen=wasm-bindgen
if ! command -v "$bindgen" >/dev/null 2>&1 ||
  [ "$("$bindgen" --version | awk '{ print $2 }')" != "$version" ]; then
  bindgen=target/web-tools/bin/wasm-bindgen
  if [ ! -x "$bindgen" ] || [ "$("$bindgen" --version | awk '{ print $2 }')" != "$version" ]; then
    echo "installing wasm-bindgen-cli $version into target/web-tools"
    cargo install --locked --root target/web-tools --version "$version" wasm-bindgen-cli
  fi
fi

cargo build --profile web --target wasm32-unknown-unknown -p diagrove-web

rm -rf "$out"
mkdir -p "$out/pkg"
"$bindgen" --target web --no-typescript --out-dir "$out/pkg" \
  target/wasm32-unknown-unknown/web/diagrove_web.wasm
cp -R web/. "$out/"

bytes="$(wc -c <"$out/pkg/diagrove_web_bg.wasm" | tr -d ' ')"
echo "built $out/ (diagrove_web_bg.wasm: $bytes bytes, $(gzip -9 -c "$out/pkg/diagrove_web_bg.wasm" | wc -c | tr -d ' ') gzipped)"

if [ "${1:-}" = "--serve" ]; then
  echo "serving $out/ on http://localhost:$port"
  exec python3 -m http.server "$port" --bind 127.0.0.1 --directory "$out"
fi
