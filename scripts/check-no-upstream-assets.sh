#!/usr/bin/env bash
# Fails if draw.io stencils, icons or templates have been added to the repository
# (docs/specs/01-licensing.md, R3). Those files carry separate terms and must only
# ever live in the gitignored vendor/drawio-assets/ directory.
# Also fails if anything but the README is tracked under corpus/private/, which holds
# the user's own diagrams and is measured locally only, or anything but the README and
# manifest under corpus/external/, which holds other projects' diagrams. Untracked files, including
# everything else in corpus/private/, are not looked at.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

fail=0
report() { echo "upstream asset in repository: $1 ($2)" >&2; fail=1; }

while IFS= read -r -d '' f; do
  case "$f" in
    corpus/private/README.md) ;;
    corpus/private/*) report "$f" "corpus/private is local only and must not be tracked" ;;
    corpus/external/README.md|corpus/external/manifest.tsv) ;;
    corpus/external/*) report "$f" "corpus/external is fetched locally and must not be tracked" ;;
  esac
  case "$f" in
    vendor/drawio-assets/*) report "$f" "vendor/drawio-assets must not be tracked" ;;
    */stencils/*|stencils/*) report "$f" "path contains a stencils directory" ;;
    */templates/*.drawio|templates/*.drawio) report "$f" "diagram template" ;;
  esac
  case "$f" in
    *.xml)
      # draw.io stencil libraries are XML files whose root element is <shapes>.
      if head -c 2048 "$f" | grep -q '<shapes[ >]'; then
        report "$f" "stencil library XML"
      fi
      ;;
    *.min.js)
      if grep -q -m1 'mxStencilRegistry' "$f"; then
        report "$f" "bundled upstream stencil code"
      fi
      ;;
  esac
done < <(git ls-files -z)

if [ "$fail" -ne 0 ]; then
  echo "See docs/specs/01-licensing.md, rule R3." >&2
  exit 1
fi
echo "no upstream stencil, icon or template files are tracked"
