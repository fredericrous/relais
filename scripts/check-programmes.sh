#!/usr/bin/env bash
# Every programme map under docs/programmes passes `relais programme check`:
# no two tickets share an id prefix (the one failure this script gates). Two folds that picked the same next id
# merge without a git conflict (they add different files), so CI runs this on
# the merge result with main, where both copies are present.
# Usage: scripts/check-programmes.sh [relais-binary]
set -euo pipefail
cd "$(dirname "$0")/.."
bin=${1:-target/debug/relais}
rc=0
for dir in docs/programmes/*/; do
  dir=${dir%/}
  [ -f "$dir/map.md" ] || continue
  # Only the duplicate-id problems fail here: the other checks (a `repos`
  # name that must be a checkout beside this one) depend on the machine.
  code=0
  out=$("$bin" programme check --no-fetch "$dir" 2>&1) || code=$?
  # 0 clean, 2 problems found; anything else means nothing was checked.
  if [ "$code" -ne 0 ] && [ "$code" -ne 2 ]; then
    printf '%s\n' "$out" >&2
    echo "check-programmes: $dir: relais exited $code" >&2
    rc=1
    continue
  fi
  dups=$(printf '%s\n' "$out" | grep 'is also used by' || true)
  if [ -n "$dups" ]; then
    printf '%s\n' "$dups" >&2
    rc=1
  fi
done
exit "$rc"
