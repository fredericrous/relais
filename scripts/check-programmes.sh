#!/usr/bin/env bash
# Every programme map under docs/programmes passes `relais programme check`
# on the id rules this script gates:
# - no two tickets share an id (legacy numbered ids);
# - every ticket added since the merge-base with <ref> has an id that
#   `relais programme new-ticket` allocated: a reservation under
#   refs/programmes/ids/<slug>/<pair> that records the file's stem (ADR-0116).
# One reservation names one stem, so two PRs that each pass cannot put a
# duplicate on main. The other checks (a `repos` name that must be a
# checkout beside this one) depend on the machine and do not fail here.
#
# The id refs must be fetched first:
#   git fetch origin '+refs/programmes/ids/*:refs/programmes/ids/*'
#
# Usage: scripts/check-programmes.sh [relais-binary] [ref]   (ref: origin/main)
# Exit: 0 clean; 2 an id problem; 23 the id refs were not fetched, so
# nothing about allocation was proven; 1 relais failed to check a map.
set -euo pipefail
cd "$(dirname "$0")/.."
bin=${1:-target/debug/relais}
ref=${2:-origin/main}
rc=0
unverified=0
for dir in docs/programmes/*/; do
  dir=${dir%/}
  [ -f "$dir/map.md" ] || continue
  code=0
  out=$("$bin" programme check --no-fetch --with-ref "$ref" "$dir" 2>&1) || code=$?
  # 0 clean, 2 problems found; anything else means nothing was checked.
  if [ "$code" -ne 0 ] && [ "$code" -ne 2 ]; then
    printf '%s\n' "$out" >&2
    echo "check-programmes: $dir: relais exited $code" >&2
    rc=1
    continue
  fi
  found=$(printf '%s\n' "$out" | grep -E 'is also used by|was never allocated|added after the allocator' || true)
  if [ -n "$found" ]; then
    printf '%s\n' "$found" >&2
    [ "$rc" -eq 1 ] || rc=2
  fi
  if printf '%s\n' "$out" | grep -q '^unverified: id refs not fetched'; then
    unverified=1
  fi
done
if [ "$unverified" -eq 1 ]; then
  echo "check-programmes: unverified: id refs not fetched; run git fetch origin '+refs/programmes/ids/*:refs/programmes/ids/*'" >&2
  [ "$rc" -ne 0 ] || rc=23
fi
exit "$rc"
