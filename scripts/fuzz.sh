#!/usr/bin/env bash
# Runs one cargo-fuzz target from fuzz/ (tracker M1-31).
#
#   scripts/fuzz.sh <target> [seconds]     run a target (default 600 seconds)
#   scripts/fuzz.sh --seed                 only (re)build the seed corpora
#   scripts/fuzz.sh --list                 list the targets
#
# Targets: import, import_compressed, style, pipeline, pipeline_cells, roundtrip,
# clipboard, image.
#
# Needs a nightly toolchain and cargo-fuzz:
#   rustup toolchain install nightly
#   cargo install cargo-fuzz
#
# Seed corpora are copied from corpus/unit and corpus/feature into fuzz/corpus/
# (gitignored); the style target is seeded with every style string found there.
# Findings are written to fuzz/artifacts/<target>/. Reproduce one with
#   cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<file>
# Extra arguments after the seconds are passed to libFuzzer.
set -euo pipefail
cd "$(dirname "$0")/.."

targets="import import_compressed style pipeline pipeline_cells roundtrip clipboard image"

seed() {
  local t
  for t in import pipeline roundtrip; do
    mkdir -p "fuzz/corpus/$t"
    cp corpus/unit/*.drawio corpus/feature/*.drawio "fuzz/corpus/$t/"
  done

  # import_compressed: the page XML (the <mxGraphModel> element) behind a mode byte.
  mkdir -p fuzz/corpus/import_compressed
  local f name
  for f in corpus/unit/*.drawio corpus/feature/*.drawio; do
    name="$(basename "$f" .drawio)"
    {
      printf '\0'
      tr -d '\n' <"$f" | sed -E 's/.*(<mxGraphModel.*<\/mxGraphModel>).*/\1/'
    } >"fuzz/corpus/import_compressed/$name"
  done

  # clipboard: the page XML as it is, and URL-encoded as the clipboard may hold it.
  mkdir -p fuzz/corpus/clipboard
  for f in corpus/unit/*.drawio corpus/feature/*.drawio; do
    name="$(basename "$f" .drawio)"
    tr -d '\n' <"$f" | sed -E 's/.*(<mxGraphModel.*<\/mxGraphModel>).*/\1/' >"fuzz/corpus/clipboard/$name"
  done
  printf '%%3CmxGraphModel%%3E%%3Croot%%3E%%3CmxCell%%20id%%3D%%220%%22%%2F%%3E%%3CmxCell%%20id%%3D%%221%%22%%20parent%%3D%%220%%22%%2F%%3E%%3C%%2Froot%%3E%%3C%%2FmxGraphModel%%3E' \
    >fuzz/corpus/clipboard/seed-uri

  # image: editable PNG and SVG exports of a few feature files.
  mkdir -p fuzz/corpus/image
  for f in corpus/feature/*.drawio; do
    name="$(basename "$f" .drawio)"
    cargo run --quiet --release -p diagrove-cli -- export "$f" -e -o "fuzz/corpus/image/$name.png" 2>/dev/null || true
    cargo run --quiet --release -p diagrove-cli -- export "$f" -e -o "fuzz/corpus/image/$name.svg" 2>/dev/null || true
  done

  # pipeline_cells decodes its own format; it starts from a few byte patterns.
  mkdir -p fuzz/corpus/pipeline_cells
  printf '\0' >fuzz/corpus/pipeline_cells/seed-empty
  head -c 256 /dev/zero >fuzz/corpus/pipeline_cells/seed-zeros
  head -c 200 corpus/unit/structure-flowchart.drawio >fuzz/corpus/pipeline_cells/seed-text

  # style: one file per distinct style string.
  mkdir -p fuzz/corpus/style
  local i=0 line
  cat corpus/unit/*.drawio corpus/feature/*.drawio |
    grep -oE 'style="[^"]*"' | sed -E 's/^style="(.*)"$/\1/' | sort -u |
    while IFS= read -r line; do
      i=$((i + 1))
      printf '%s' "$line" >"fuzz/corpus/style/seed-$i"
    done
}

case "${1:-}" in
  --list)
    printf '%s\n' $targets
    exit 0
    ;;
  --seed)
    seed
    exit 0
    ;;
  "")
    sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac

target="$1"
seconds="${2:-600}"
shift
[ $# -gt 0 ] && shift

case " $targets " in
  *" $target "*) ;;
  *)
    echo "unknown target '$target'; targets: $targets" >&2
    exit 2
    ;;
esac

seed

dict=()
case "$target" in
  import | pipeline | clipboard) dict=(-dict=fuzz/dict/drawio.dict) ;;
esac

# -timeout: an input that takes longer than this many seconds is reported as a hang.
# -rss_limit_mb: an input that needs more memory than this is reported as a leak/oom.
exec cargo +nightly fuzz run "$target" -- \
  -max_total_time="$seconds" -timeout=10 -rss_limit_mb=2048 -max_len=65536 \
  -print_final_stats=1 "${dict[@]}" "$@"
