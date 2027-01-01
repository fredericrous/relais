---
status: done
branch: prog/fleet-orchestrator/steely-cocoon-a-refused-report-names-a-local-branch-the-checko
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/steely-cocoon-a-refused-report-names-a-local-branch-the-checko
---
# A refused report names a local branch only when it exists

## Goal

`say_refused` (`drive/fleet.rs`) always said "its commits stay unpushed on
local branch prog/<slug>/<id>", even when the checkout holds no such branch.
Name the branch only when `refs/heads/prog/<slug>/<id>` exists in the map
repository's checkout; otherwise say this checkout holds no local branch for
it, so nothing is left unpushed here. A checkout that cannot be read counts
as unread: the line says so and that commits may stay unpushed, never that none are.

## Phase 1

- `Pass::holds_local_branch` runs `git rev-parse --verify -q refs/heads/<branch>` in `disk.repo_dir` through `reap::Real` with a 30 s wall: exit 0 present, 1 absent, else an error.
- `say_refused` words the line from it; the marker logic is unchanged.
- Tests: the existing refused-line tests expect the no-branch wording; a new
  test holds that a checkout without the branch says so and one with it names it.

## Features

`features/share-state-between-nodes.md`: the refused-report rule now states the three wordings.

## Verification

`cargo test -p greenlift refus` (fleet tests, all with a real checkout): a checkout
without `prog/p/t1` says no local branch is held; with the branch it names it; a
missing checkout says it could not be read and commits may stay unpushed.

## Code review

backend, lang:rust
