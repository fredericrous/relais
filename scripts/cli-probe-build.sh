#!/usr/bin/env bash
# Builds target/debug/greenlift for `greenspotter cli-probe` (greenspotter.toml).
#
# At push the gate runs in a throwaway checkout of the pushed commit, whose
# target/ is always empty: a cold build of minutes, on every push. greengate
# names the worktree the push comes from in GREENGATE_WORKTREE. When that
# worktree has a debug build, is clean and holds the same tree, the build runs
# there, where cargo reuses it, and the binary is copied here. In every other
# case (dirty, another tree, never built) it says why on stderr and builds
# here, from cold. A build under way in that worktree is waited for. Past its
# time limit greenspotter kills this script alone: a cargo it started goes on.
#
# greenlift has no example: `--examples` makes cargo enable the dev-dependencies'
# `testing` features, as `cargo test` does, so tests already built are reused.
# Without it 17 crates compile again.
#
# Usage: scripts/cli-probe-build.sh   (from the repository root)
# Exit: 0 built; 2 an unexpected argument; otherwise the status of the command
# that failed, normally cargo's (101).
set -euo pipefail
case $#:${1:-} in
  0:) ;;
  1:-h | 1:--help)
    sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  *)
    echo "cli-probe-build: unexpected arguments: $*; see scripts/cli-probe-build.sh --help" >&2
    exit 2
    ;;
esac

# A hook's GIT_DIR would answer for its own repository, not for `git -C`.
# shellcheck disable=SC2046 # one variable name per word
unset $(git rev-parse --local-env-vars)

# `--target-dir` overrides CARGO_TARGET_DIR and a configured target directory, so
# the binary copied below is the one just built.
# holds-until: a machine sets `build.target` or CARGO_BUILD_TARGET — cargo then
# writes to target/<triple>/debug, and the copy must read from there.
build=(cargo build -q --bin greenlift --examples --target-dir target)
from=${GREENGATE_WORKTREE:-}

# Sets `why` to what keeps the build of `from` from standing for this checkout,
# empty when nothing does. No optional lock: a session is at work there.
judge() {
  local here there changes
  why="git could not read $from"
  here=$(git rev-parse 'HEAD^{tree}') || return 0
  there=$(git -C "$from" rev-parse 'HEAD^{tree}') || return 0
  changes=$(git --no-optional-locks -C "$from" status --porcelain --untracked-files=normal) || return 0
  if [ "$here" != "$there" ]; then
    why="$from is on another tree"
  elif [ -n "$changes" ]; then
    why="$from has uncommitted changes"
  else
    why=
  fi
}

if [ -n "$from" ] && ! [ "$from" -ef . ]; then
  if [ -d "$from/target/debug" ]; then
    judge
  else
    why="$from has no debug build"
  fi
  if [ -z "$why" ]; then
    echo "cli-probe-build: reusing the debug build of $from" >&2
    rc=0
    (cd "$from" && "${build[@]}") || rc=$?
    # Copied before the second look, so a later build there is never taken.
    if [ "$rc" = 0 ]; then
      mkdir -p target/debug
      cp "$from/target/debug/greenlift" target/debug/greenlift.new
    fi
    # An edit or a commit made there meanwhile may be in the binary, or be why
    # the build failed: only an unmoved tree is an answer.
    # holds-until: the gate blocks a push — an edit made and reverted during
    # the build goes unseen, which only a warn gate can accept.
    judge
    if [ -z "$why" ]; then
      if [ "$rc" != 0 ]; then
        # Last, so it survives greenspotter's 20-line tail of the build.
        echo "cli-probe-build: the build failed in $from; rerun there: ${build[*]}" >&2
        exit "$rc"
      fi
      mv -f target/debug/greenlift.new target/debug/greenlift
      exit 0
    fi
  fi
  echo "cli-probe-build: $why; building here" >&2
fi
exec "${build[@]}"
