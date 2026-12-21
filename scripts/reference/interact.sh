#!/usr/bin/env bash
# Produces the expected files of the interaction judge with real draw.io
# (docs/specs/12-evals.md, "Pointer interactions against draw.io").
#
# Usage: scripts/reference/interact.sh [--no-render] [--keep <dir>] [--jobs N] <cases-dir>
#
# For every case of <cases-dir>/manifest.tsv:
#   1. the pinned draw.io editor, driven headlessly inside the reference
#      environment's export container (interact-driver.js), opens NAME.drawio,
#      saves it unedited, receives the events of NAME.script.json as real
#      browser input on its canvas, and saves again;
#   2. `diagrove interactions --build-expected` applies the difference between
#      the two saves to the source and writes NAME.expected.drawio;
#   3. draw.io opens each expected file and saves it, and that save must equal
#      its save from step 1: the expected file is the same document to draw.io
#      as draw.io's own result;
#   4. render.sh renders NAME.expected.ref.png (skipped with --no-render).
#
# --jobs N runs N browsers side by side (default 3). --keep <dir> keeps
# draw.io's raw saves there for inspection. Nothing of draw.io's is committed
# except these outputs on files written for Diagrove.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
render=1
keep=""
jobs=3
while [ $# -gt 0 ]; do
  case "$1" in
    --no-render) render=0; shift ;;
    --keep) keep="$2"; shift 2 ;;
    --jobs) jobs="$2"; shift 2 ;;
    *) break ;;
  esac
done
[ $# -eq 1 ] || { echo "usage: $0 [--no-render] [--keep <dir>] [--jobs N] <cases-dir>" >&2; exit 2; }
cases="$(cd "$1" && pwd)"

docker compose -f "$here/compose.yml" up -d --build --quiet-pull >/dev/null
container="$(docker compose -f "$here/compose.yml" ps -q export)"
[ -n "$container" ] || { echo "the export container is not running" >&2; exit 1; }

if [ -n "$keep" ]; then mkdir -p "$keep"; work="$(cd "$keep" && pwd)"; else work="$(mktemp -d)"; fi
inside="/tmp/diagrove-interact-$$"
cleanup() {
  docker exec -u 0 "$container" rm -rf "$inside" >/dev/null 2>&1 || true
  if [ -z "$keep" ]; then rm -rf "$work"; fi
}
trap cleanup EXIT

diagrove() { (cd "$repo" && cargo run --quiet --release -p diagrove-cli -- "$@"); }

# Runs the driver over the case directory as it is now, in $jobs shards; $1 is
# the output name, further arguments go to the driver.
drive() {
  local name="$1"; shift
  # Copied files belong to another user than the one the driver runs as.
  docker exec -u 0 "$container" sh -c "rm -rf '$inside' && mkdir -p '$inside' && chmod 777 '$inside'"
  docker cp -q "$cases" "$container:$inside/cases"
  docker cp -q "$here/interact-driver.js" "$container:$inside/interact-driver.js"
  local pids=() status=0 k
  for k in $(seq 0 $((jobs - 1))); do
    docker exec "$container" node "$inside/interact-driver.js" "$inside/cases" "$inside/$name" \
      --shard "$k/$jobs" "$@" &
    pids+=("$!")
  done
  for k in "${pids[@]}"; do wait "$k" || status=1; done
  rm -rf "${work:?}/$name"
  docker cp -q "$container:$inside/$name" "$work/$name"
  return $status
}

fail=0
echo "draw.io receives the events"
drive raw || fail=1
echo "building the expected files"
diagrove interactions "$cases" --build-expected "$work/raw" || fail=1
echo "draw.io reads the expected files back"
drive resaved --resave || fail=1
diagrove interactions "$cases" --build-expected "$work/raw" --check-resaved "$work/resaved" || fail=1
echo "draw.io $(cat "$work/raw/drawio-version.txt")"

if [ "$render" = 1 ]; then
  echo "rendering the expected files"
  expected=()
  while IFS= read -r f; do
    expected+=("$f")
    rm -f "${f%.drawio}.ref.png" "${f%.drawio}".p*.ref.png
  done < <(find "$cases" -name '*.expected.drawio' | sort)
  # The export server fails under concurrent use, and render.sh skips pages
  # it already has: rerun it until nothing fails.
  rendered=1
  for _ in 1 2 3 4 5 6; do
    if "$here/render.sh" "${expected[@]}" >/dev/null 2>"$work/render.log"; then rendered=0; break; fi
    echo "$(grep -c FAIL "$work/render.log") page(s) failed to render; retrying" >&2
  done
  if [ "$rendered" != 0 ]; then cat "$work/render.log" >&2; fail=1; fi
fi
exit $fail
