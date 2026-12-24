#!/bin/sh
# Writes corpus/judge/mermaid/expected from the sources beside it, with upstream
# Mermaid 13.0.0 in a container. With --check it writes nothing and fails when the
# committed files are not what upstream gives. The container runs without a network.
#
#   scripts/reference/mermaid/run.sh [--check]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
image=diagrove-mermaid-oracle:13.0.0
docker build --quiet --tag "$image" "$here" >/dev/null
mkdir -p "$root/corpus/judge/mermaid/expected"
exec docker run --rm --network none --user "$(id -u):$(id -g)" \
  --volume "$root/corpus/judge/mermaid:/corpus" "$image" "$@"
