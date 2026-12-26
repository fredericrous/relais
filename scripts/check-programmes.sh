#!/usr/bin/env bash
# Every programme map under docs/programmes passes `greenlift programme check`
# on the id rules this script gates:
# - no two tickets share an id (legacy numbered ids);
# - every ticket added since the merge-base with <ref> has an id that
#   `greenlift programme new-ticket` allocated: a reservation under
#   refs/programmes/ids/<slug>/<pair> that records the file's stem (ADR-0116).
# One reservation names one stem, so two PRs that each pass cannot put a
# duplicate on main, while every merge waits for this check. The other
# checks (a `repos` name that must be a checkout beside this one) depend on
# the machine and do not fail here.
#
# The id refs must be fetched first:
#   git fetch origin '+refs/programmes/ids/*:refs/programmes/ids/*'
#
# Usage: scripts/check-programmes.sh [greenlift-binary] [ref]   (ref: origin/main)
# Exit: 0 clean; 2 an id problem; 23 the id refs were not fetched, so
# nothing about allocation was proven; 1 greenlift failed to check a map.
# When several apply, 1 wins over 2, and 2 over 23.
#
# The patterns below match the text of `greenlift programme check`
# (crates/greenlift-programme/src/programme/analysis.rs, the id and
# duplicate messages; crates/greenlift/src/cli/programme/check.rs, the
# `unverified` line). The test the_ci_gate_exits_2_on_unallocated_ids_0_when_clean_and_23_without_the_refs
# in crates/greenlift/tests/it/programme_ids.rs pins them.
set -euo pipefail
case ${1:-} in
  -h | --help)
    sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  -*)
    echo "check-programmes: unknown option $1; see scripts/check-programmes.sh --help" >&2
    exit 2
    ;;
esac
cd "$(dirname "$0")/.."
bin=${1:-target/debug/greenlift}
ref=${2:-origin/main}
rc=0
unverified=()
never=0
for dir in docs/programmes/*/; do
  dir=${dir%/}
  [ -f "$dir/map.md" ] || continue
  code=0
  out=$("$bin" programme check --no-fetch --with-ref="$ref" "$dir" 2>&1) || code=$?
  # 0 clean, 2 problems found; anything else means nothing was checked.
  if [ "$code" -ne 0 ] && [ "$code" -ne 2 ]; then
    printf '%s\n' "$out" >&2
    echo "check-programmes: $dir: greenlift exited $code" >&2
    rc=1
    continue
  fi
  found=$(grep -E 'is also used by|was never allocated|added after the allocator' <<<"$out" || true)
  if [ -n "$found" ]; then
    echo "check-programmes: $(grep -c . <<<"$found") id problem(s) in $dir:" >&2
    printf '%s\n' "$found" >&2
    [ "$rc" -eq 1 ] || rc=2
    if grep -q 'was never allocated' <<<"$found"; then
      never=1
    fi
  fi
  if grep -q 'unverified: id refs not fetched' <<<"$out"; then
    unverified+=("$dir")
  fi
done
fetch="git fetch origin '+refs/programmes/ids/*:refs/programmes/ids/*'"
if [ "$never" -eq 1 ]; then
  echo "check-programmes: if an id was reserved recently, refresh the refs first: $fetch" >&2
fi
if [ "${#unverified[@]}" -gt 0 ]; then
  echo "check-programmes: unverified: id refs not fetched for ${unverified[*]}; run $fetch" >&2
  [ "$rc" -ne 0 ] || rc=23
fi
exit "$rc"
