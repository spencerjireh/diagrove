#!/usr/bin/env bash
# Fetches the external corpus tier: diagrams published by other open-source projects,
# listed in corpus/external/manifest.tsv with the exact commit each is taken from.
# The files are written to corpus/external/, which is gitignored: they belong to their
# projects and are never committed here (docs/specs/01-licensing.md, R4).
#
# Usage: scripts/fetch-external-corpus.sh [--force]
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

force=0
[ "${1:-}" = "--force" ] && force=1
dir=corpus/external
manifest="$dir/manifest.tsv"
fetched=0 kept=0 failed=0

while IFS=$'\t' read -r name repo commit path licence; do
  case "$name" in ''|\#*) continue ;; esac
  out="$dir/$name"
  if [ -f "$out" ] && [ "$force" -eq 0 ]; then
    kept=$((kept + 1))
    continue
  fi
  # Paths can hold spaces; encode each segment.
  encoded=$(printf '%s' "$path" | sed 's/%/%25/g; s/ /%20/g; s/#/%23/g; s/?/%3F/g')
  url="https://raw.githubusercontent.com/$repo/$commit/$encoded"
  if curl -fsSL --max-time 60 --max-filesize 5000000 -o "$out.part" "$url" \
    && grep -q -m1 '<mxfile\|<mxGraphModel' "$out.part"; then
    mv "$out.part" "$out"
    fetched=$((fetched + 1))
    echo "ok    $name ($licence)"
  else
    rm -f "$out.part"
    failed=$((failed + 1))
    echo "FAIL  $name from $url" >&2
  fi
done < "$manifest"

echo "$fetched fetched, $kept already present, $failed failed"
[ "$failed" -eq 0 ]
