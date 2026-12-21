#!/usr/bin/env bash
# Renders reference PNGs for corpus files with real draw.io.
# Usage: scripts/reference/render.sh [--force] <dir-or-file>...
# For each X.drawio writes X.ref.png for the first page and X.pN.ref.png for page N
# of a multi-page file (scale 1, transparent background).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
url="http://127.0.0.1:18000/"
force=0
if [ "${1:-}" = "--force" ]; then force=1; shift; fi
[ $# -gt 0 ] || { echo "usage: $0 [--force] <dir-or-file>..." >&2; exit 2; }

docker compose -f "$here/compose.yml" up -d --build --quiet-pull >/dev/null
for _ in $(seq 1 60); do
  if curl -s -o /dev/null -m 2 "$url"; then break; fi
  sleep 1
done

files=()
for arg in "$@"; do
  if [ -d "$arg" ]; then
    while IFS= read -r f; do files+=("$f"); done < <(find "$arg" -name '*.drawio' | sort)
  else
    files+=("$arg")
  fi
done

# Renders page number $2 (from 1) of file $1 to $3.
render_page() {
  local f="$1" page="$2" out="$3" tmp code
  tmp="$(mktemp)"
  code="$(curl -sS -m 120 -o "$tmp" -w '%{http_code}' \
    --data-urlencode "format=png" --data-urlencode "scale=1" --data-urlencode "border=0" \
    --data-urlencode "from=$((page - 1))" \
    --data-urlencode "xml@$f" "$url" || true)"
  if [ "$code" = "200" ] && head -c 8 "$tmp" | grep -q PNG; then
    mv "$tmp" "$out"; echo "ok   $out"
  else
    rm -f "$tmp"; echo "FAIL $f page $page (http $code)" >&2; return 1
  fi
}

fail=0
for f in "${files[@]}"; do
  # A file whose root is a bare mxGraphModel has no diagram element and one page;
  # grep finding nothing must not end the run.
  pages="$(grep -o '<diagram[ >]' "$f" | wc -l | tr -d ' ' || true)"
  [ "$pages" -ge 1 ] || pages=1
  for page in $(seq 1 "$pages"); do
    if [ "$page" = 1 ]; then out="${f%.drawio}.ref.png"; else out="${f%.drawio}.p$page.ref.png"; fi
    if [ -f "$out" ] && [ "$force" = 0 ]; then continue; fi
    render_page "$f" "$page" "$out" || fail=1
  done
done
exit $fail
