+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Bring the detached live relais checkout up to origin/main

## Question

Filed by the fold of
[t36](../relais-modularise/t36-split-cli-programme-files.md) (PR #1253). The
live checkout `/Users/fredericrous/Developer/Perso/relais` sits on a detached
HEAD, 455 commits behind origin/main on 2026-12-20, so `greengate ship` left it
alone and suggested `git -C /Users/fredericrous/Developer/Perso/relais pull
--ff-only`, which fails on a detached HEAD. Drive and fold runs share that
checkout and start their worktrees from origin/main, so nothing breaks today,
but every session there starts with a stale-base warning.

How is the live checkout moved to origin/main safely, and should `greengate
ship` (or the drive) do it when the checkout is detached, clean and unused?

## Look at

- `git -C /Users/fredericrous/Developer/Perso/relais status -sb` and
  `greenbelay board --repo relais`: who works there before any move.
- `greengate ship`'s fast-forward step and its detached-HEAD branch.

## Answer looks like

When the checkout is clean and no session holds it,
`git -C /Users/fredericrous/Developer/Perso/relais checkout --detach origin/main`
(after a fetch) moves it, and the answer records whether `greengate ship`
should do the same for a detached checkout, filed in greengate's follow-ups if
so.

## Not yet specified

None.

## Out of scope

- Putting the live checkout back on a branch.
