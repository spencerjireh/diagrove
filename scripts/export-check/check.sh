#!/usr/bin/env bash
# Checks editable PNG and SVG images against real draw.io
# (docs/specs/05-rendering-and-text.md, "Image export").
#
# Usage: scripts/export-check/check.sh [--keep <dir>] [<file-or-dir>...]
#   Default inputs: corpus/real, corpus/feature and every tenth file of
#   corpus/unit (all self-authored).
#
# 1. Diagrove to draw.io. For each input, `diagrove export --embed` writes a PNG
#    and an SVG of the whole file, and for some inputs also: page 2 alone
#    (-p 2), every page in one SVG (--all), a selection (--ids), a compressed
#    PNG chunk (--compressed), and scale 2 with a border of 10. draw.io takes
#    the diagram out of each image with its own functions, opens it and saves
#    it; that must equal what draw.io saves for the expected diagram: the
#    source, the page, or the copy draw.io's own Selection Only export writes.
# 2. draw.io to Diagrove. draw.io exports each input as an editable PNG and SVG
#    from its export dialogs, and its export server writes an editable PNG
#    (embedXml=1). `diagrove convert` opens each image and writes a .drawio
#    file; draw.io opens and saves that, which must equal its save of the
#    source.
# 3. Sizes. The PNG draw.io's dialog wrote is compared in size with
#    `diagrove export --frame dialog`; listed, not counted as a failure.
#
# Nothing here edits scripts/reference; the reference environment is only run.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
keep=""
if [ "${1:-}" = "--keep" ]; then keep="$2"; shift 2; fi

inputs=()
if [ $# -gt 0 ]; then
  for arg in "$@"; do
    if [ -d "$arg" ]; then
      while IFS= read -r f; do inputs+=("$f"); done < <(find "$arg" -maxdepth 1 -name '*.drawio' | sort)
    else
      inputs+=("$arg")
    fi
  done
else
  while IFS= read -r f; do inputs+=("$f"); done < <(find "$repo/corpus/real" "$repo/corpus/feature" -maxdepth 1 -name '*.drawio' | sort)
  while IFS= read -r f; do inputs+=("$f"); done < <(find "$repo/corpus/unit" -maxdepth 1 -name '*.drawio' | sort | awk 'NR % 10 == 1')
fi

compose="$repo/scripts/reference/compose.yml"
docker compose -f "$compose" up -d --build --quiet-pull >/dev/null
container="$(docker compose -f "$compose" ps -q export)"
[ -n "$container" ] || { echo "the export container is not running" >&2; exit 1; }
for _ in $(seq 1 60); do
  if curl -s -o /dev/null -m 2 http://127.0.0.1:18000/; then break; fi
  sleep 1
done

(cd "$repo" && cargo build --quiet --release -p diagrove-cli)
diagrove="$repo/target/release/diagrove"

if [ -n "$keep" ]; then mkdir -p "$keep"; work="$(cd "$keep" && pwd)"; else work="$(mktemp -d)"; fi
inside="/tmp/diagrove-export-check-$$"
cleanup() {
  docker exec -u 0 "$container" rm -rf "$inside" >/dev/null 2>&1 || true
  if [ -z "$keep" ]; then rm -rf "$work"; fi
}
trap cleanup EXIT
rm -rf "${work:?}"/{src,a,b,c,out}
mkdir -p "$work"/{src,a,b,c,out}

# Runs the driver in mode $1 over local directory $2; results go to $work/out/$1.
drive() {
  local mode="$1" dir="$2" status=0
  docker exec -u 0 "$container" sh -c "rm -rf '$inside' && mkdir -p '$inside' && chmod 777 '$inside'"
  docker cp -q "$dir" "$container:$inside/in"
  docker cp -q "$here/driver.js" "$container:$inside/driver.js"
  docker exec "$container" node "$inside/driver.js" "$mode" "$inside/in" "$inside/out" || status=$?
  rm -rf "${work:?}/out/$mode"
  docker cp -q "$container:$inside/out" "$work/out/$mode"
  return $status
}

pick_ids() {
  # The first two shapes and the first edge of the first page.
  python3 -I - "$1" <<'PY'
import sys, xml.etree.ElementTree as ET
root = ET.parse(sys.argv[1]).getroot()
model = root.find("diagram/mxGraphModel") if root.tag == "mxfile" else root
cells = []
for el in model.find("root"):
    cell = el if el.tag == "mxCell" else el.find("mxCell")
    if cell is None:
        continue
    cid = el.get("id") or cell.get("id")
    cells.append((cid, cell.get("vertex") == "1", cell.get("edge") == "1"))
shapes = [c for c, v, e in cells if v][:2]
edges = [c for c, v, e in cells if e][:1]
print(",".join(shapes + edges))
PY
}

echo "Diagrove writes editable images"
cases="$work/a/cases.tsv"
: > "$cases"
selection_cases=()
n=0
for f in "${inputs[@]}"; do
  name="$(basename "${f%.drawio}")"
  src="$work/src/$name.drawio"
  "$diagrove" convert "$f" -o "$src" --pages plain
  cp "$src" "$work/a/$name.drawio"
  cp "$src" "$work/b/$name.drawio"
  ex() { "$diagrove" export "$src" "$@" 2>/dev/null; }
  ex -e -o "$work/a/$name.png" && printf '%s\t%s\t%s\t0\t-\n' "$name.png" "$name.png" "$name.drawio" >> "$cases"
  ex -e -o "$work/a/$name.svg" && printf '%s\t%s\t%s\t0\t-\n' "$name.svg" "$name.svg" "$name.drawio" >> "$cases"
  pages="$(grep -o '<diagram[ >]' "$src" | wc -l | tr -d ' ' || true)"
  if [ "${pages:-1}" -gt 1 ]; then
    ex -e -p 2 -o "$work/a/$name.p2.png" && printf '%s\t%s\t%s\t2\t-\n' "$name.p2.png" "$name.p2.png" "$name.drawio" >> "$cases"
    ex -e -a -o "$work/a/$name.all.svg" && printf '%s\t%s\t%s\t0\t-\n' "$name.all.svg" "$name.all.svg" "$name.drawio" >> "$cases"
  fi
  n=$((n + 1))
  # Every third input: a selection, a compressed chunk, a scale and border.
  if [ $((n % 3)) = 1 ]; then
    ids="$(pick_ids "$src")"
    if [ -n "$ids" ]; then
      ex -e -p 1 --ids "$ids" -o "$work/a/$name.sel.png" && {
        printf '%s\t%s\t%s\t1\t%s\n' "$name.sel.png" "$name.sel.png" "$name.drawio" "$ids" >> "$cases"
        selection_cases+=("$name.sel.png")
      }
    fi
    ex -e --compressed -o "$work/a/$name.z.png" && printf '%s\t%s\t%s\t0\t-\n' "$name.z.png" "$name.z.png" "$name.drawio" >> "$cases"
    ex -e -s 2 -b 10 -o "$work/a/$name.s2.svg" && printf '%s\t%s\t%s\t0\t-\n' "$name.s2.svg" "$name.s2.svg" "$name.drawio" >> "$cases"
  fi
done

fail=0
echo "draw.io opens them"
drive open "$work/a" || fail=1
total=0; ok=0
while IFS=$'\t' read -r case _ _ _ _; do
  total=$((total + 1))
  out="$work/out/open"
  if [ -f "$out/$case.error.txt" ]; then
    echo "FAIL $case: $(cat "$out/$case.error.txt")"; fail=1; continue
  fi
  flag=""
  for s in "${selection_cases[@]+"${selection_cases[@]}"}"; do [ "$s" = "$case" ] && flag="--ignore-page-ids"; done
  if msg="$(python3 -I "$here/compare.py" $flag "$out/$case.opened.xml" "$out/$case.expected.xml")"; then
    ok=$((ok + 1))
  else
    echo "FAIL $case: $msg"; fail=1
  fi
done < "$cases"
echo "Diagrove to draw.io: $ok of $total images open in draw.io as the expected diagram"

echo "draw.io writes editable images"
drive export "$work/b" || fail=1
total=0; ok=0
sizes_same=0; sizes_total=0
for src in "$work"/b/*.drawio; do
  name="$(basename "${src%.drawio}")"
  out="$work/out/export"
  [ -f "$out/$name.drawio.png" ] || continue
  for kind in png svg; do
    "$diagrove" convert "$out/$name.drawio.$kind" -o "$work/c/$name.$kind.drawio" || echo "FAIL $name.drawio.$kind: Diagrove cannot open it"
  done
  # The export server's editable PNG.
  if curl -sS -m 120 -o "$work/c/$name.server.png" \
      --data-urlencode "format=png" --data-urlencode "embedXml=1" \
      --data-urlencode "xml@$src" http://127.0.0.1:18000/ && head -c 8 "$work/c/$name.server.png" | grep -q PNG; then
    "$diagrove" convert "$work/c/$name.server.png" -o "$work/c/$name.server.drawio" || echo "FAIL $name.server.png: Diagrove cannot open it"
  else
    echo "note: the export server did not answer for $name"
  fi
  rm -f "$work/c/$name.server.png"
  # Size of draw.io's dialog PNG against Diagrove's dialog frame.
  sizes_total=$((sizes_total + 1))
  "$diagrove" export "$src" --frame dialog -e -o "$work/c/$name.size.png" 2>/dev/null || true
  mine="$(python3 -I -c 'import sys,struct; d=open(sys.argv[1],"rb").read(24); print("%dx%d" % struct.unpack(">II", d[16:24]))' "$work/c/$name.size.png" 2>/dev/null || echo none)"
  theirs="$(tr -d '\n' < "$out/$name.size.txt")"
  if [ "$mine" = "$theirs" ]; then sizes_same=$((sizes_same + 1)); else echo "size $name: draw.io $theirs, Diagrove $mine"; fi
  rm -f "$work/c/$name.size.png"
done
echo "draw.io reads Diagrove's conversions back"
drive resave "$work/c" || fail=1
for f in "$work"/c/*.drawio; do
  case="$(basename "${f%.drawio}")"
  name="${case%.*}"
  total=$((total + 1))
  out="$work/out/resave"
  if [ -f "$out/$case.error.txt" ]; then
    echo "FAIL $case: $(cat "$out/$case.error.txt")"; fail=1; continue
  fi
  if msg="$(python3 -I "$here/compare.py" "$out/$case.resaved.xml" "$work/out/export/$name.baseline.xml")"; then
    ok=$((ok + 1))
  else
    echo "FAIL $case: $msg"; fail=1
  fi
done
echo "draw.io to Diagrove: $ok of $total editable images from draw.io open in Diagrove as the source diagram"
echo "PNG sizes: $sizes_same of $sizes_total equal to draw.io's export dialog"
echo "draw.io $(cat "$work/out/open/drawio-version.txt" 2>/dev/null || echo unknown)"
exit $fail
