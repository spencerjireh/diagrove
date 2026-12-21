#!/usr/bin/env bash
# Spot check of the clipboard encoder against real draw.io (docs/specs/04-drawio-compat.md,
# "Clipboard"): for each given .drawio file, every cell in a visible layer of the first
# page is encoded as clipboard XML, wrapped as a one-page file, rendered by the reference
# container, and compared pixel by pixel with a render of the file itself. Files without
# a reference render (X.ref.png) are skipped. Set KEEP=<dir> to keep differing images.
#
# Usage: scripts/clipboard-spot-check.sh <file-or-dir>...
# Needs Docker (compose project diagrove-reference, port 18000).
set -euo pipefail
cd "$(dirname "$0")/.."
url="http://127.0.0.1:18000/"
[ $# -gt 0 ] || { echo "usage: $0 <file-or-dir>..." >&2; exit 2; }

docker compose -f scripts/reference/compose.yml up -d --build --quiet-pull >/dev/null
for _ in $(seq 1 60); do
  if curl -s -o /dev/null -m 2 "$url"; then break; fi
  sleep 1
done
cargo build -q --release -p diagrove-compat-drawio --example clip
cargo build -q --release -p diagrove-cli --example png_compare
clip=target/release/examples/clip
compare=target/release/examples/png_compare

files=()
for arg in "$@"; do
  if [ -d "$arg" ]; then
    while IFS= read -r f; do files+=("$f"); done < <(find "$arg" -name '*.drawio' | sort)
  else
    files+=("$arg")
  fi
done

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
same=0; differ=0; skipped=0
for f in "${files[@]}"; do
  ref="${f%.drawio}.ref.png"
  if [ ! -f "$ref" ]; then skipped=$((skipped + 1)); continue; fi
  {
    printf '<mxfile><diagram id="clip" name="Page-1">'
    "$clip" "$f"
    printf '</diagram></mxfile>'
  } >"$work/clip.drawio"
  # The container is shared and now and then answers 500 under load: three tries.
  ok=1
  for src in "$work/clip.drawio" "$f"; do
    out="$work/clip.png"; [ "$src" = "$f" ] && out="$work/source.png"
    code=000
    for _ in 1 2 3; do
      code="$(curl -sS -m 120 -o "$out" -w '%{http_code}' \
        --data-urlencode "format=png" --data-urlencode "scale=1" --data-urlencode "border=0" \
        --data-urlencode "from=0" --data-urlencode "xml@$src" "$url" || true)"
      [ "$code" = "200" ] && break
      sleep 2
    done
    if [ "$code" != "200" ]; then
      echo "FAIL   $f (http $code rendering $src)"; ok=0; break
    fi
  done
  if [ "$ok" = 0 ]; then differ=$((differ + 1)); continue; fi
  if result="$("$compare" "$work/clip.png" "$work/source.png")"; then
    same=$((same + 1))
  else
    echo "DIFFER $f: $result"; differ=$((differ + 1))
    if [ -n "${KEEP:-}" ]; then
      mkdir -p "$KEEP"; n="$(basename "$f" .drawio)"
      cp "$work/clip.png" "$KEEP/$n.clip.png"; cp "$work/source.png" "$KEEP/$n.source.png"
      cp "$work/clip.drawio" "$KEEP/$n.clip.drawio"
    fi
  fi
done
echo "$same identical, $differ differ, $skipped without a reference render"
[ "$differ" = 0 ]
