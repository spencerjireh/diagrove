#!/usr/bin/env bash
# Builds the editor shell into dist-editor/ (gitignored): the page from
# crates/app/web/ plus the diagrove-app crate compiled to WebAssembly.
#
#   scripts/build-app.sh          build
#   scripts/build-app.sh --serve  build, then serve dist-editor/ on http://localhost:8018
#
# Needs the wasm32-unknown-unknown target. The wasm-bindgen CLI is found or
# installed exactly as scripts/build-web.sh does it. Set DIAGROVE_APP_PORT to serve
# on another port. corpus/real is copied to dist-editor/samples so that the page
# parameter ?file=samples/<name>.drawio opens a diagram without the file picker.
# The fonts under assets/fonts are compiled into the module; their licence texts are
# copied to dist-editor/licenses/fonts/<family>/ so that every copy carries them.
set -euo pipefail
cd "$(dirname "$0")/.."

out=dist-editor
port="${DIAGROVE_APP_PORT:-8018}"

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

cargo build --profile web --target wasm32-unknown-unknown -p diagrove-app

rm -rf "$out"
mkdir -p "$out/pkg" "$out/samples"
"$bindgen" --target web --no-typescript --out-dir "$out/pkg" \
  target/wasm32-unknown-unknown/web/diagrove_app.wasm
cp -R crates/app/web/. "$out/"
cp corpus/real/*.drawio "$out/samples/"
for dir in assets/fonts/*/; do
  family="$(basename "$dir")"
  mkdir -p "$out/licenses/fonts/$family"
  find "$dir" -maxdepth 1 -type f ! -name '*.ttf' ! -name '*.woff2' \
    -exec cp {} "$out/licenses/fonts/$family/" \;
done

wasm="$out/pkg/diagrove_app_bg.wasm"
js="$out/pkg/diagrove_app.js"
echo "built $out/"
echo "  diagrove_app_bg.wasm: $(wc -c <"$wasm" | tr -d ' ') bytes, $(gzip -9 -c "$wasm" | wc -c | tr -d ' ') gzipped"
echo "  diagrove_app.js:      $(wc -c <"$js" | tr -d ' ') bytes, $(gzip -9 -c "$js" | wc -c | tr -d ' ') gzipped"

if [ "${1:-}" = "--serve" ]; then
  echo "serving $out/ on http://localhost:$port"
  exec python3 -m http.server "$port" --bind 127.0.0.1 --directory "$out"
fi
