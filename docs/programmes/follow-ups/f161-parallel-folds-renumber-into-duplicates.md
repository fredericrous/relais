+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Parallel folds renumber duplicate ids into new duplicates

## Question

Filed while folding f85 (2026-12-13). Several `done` ticks fold into the
follow-ups map at the same time, and each one picks the next free id from its
own base. When `relais programme check` reports a duplicate, each fold also
renumbers the duplicates on its own. These PRs merge without conflicts
because they add or rename different files, so git keeps every copy:

- f82 (#961) and f84 (#962) both renumbered the old f122/f123 duplicates and
  left byte-identical copies under two ids each.
- f89 (#966) and f109 (#965) filed new tickets on ids that had already been
  taken.
- The next folds (f88 #972, f111 #973) renumbered again, and main still had
  five duplicates (f140 to f144).

How should a fold claim a new id so that two folds running at once cannot take
the same one? Options include a check in CI that fails a PR whose ids collide
with main's at merge time (rather than only at the base), the driver serialising
folds of one map, or ids that cannot collide (a per-session suffix).

## Look at

- `relais programme check` and its duplicate-id message ("renumber to fNNN")
- The driver's `done` tick, which folds closures in parallel sessions
- PRs #961, #962, #965, #966, #972 and #973, and the follow-ups ids on main
  after them

## Answer looks like

A Resolution naming the mechanism that stops two folds claiming one id, built
and tested, with `relais programme check docs/programmes/follow-ups` exiting 0
on main after a run of parallel folds.

## Resolution

gist: CI fails a pull request whose merge result with main holds two tickets of one id.

A `programmes` job in CI builds relais and runs `scripts/check-programmes.sh`,
which runs `relais programme check` on each map and fails on `id fNNN is also
used by` problems. A pull request's checkout is its merge with main, so the
second of two parallel folds sees the first's file and goes red instead of
merging a duplicate; a push to main runs it as well. Seen: the script exits 0 on main; with a copy
`f161-copy.md` added it printed `f161-...md:1: id f161 is also used by
.../f161-copy.md; renumber to f182` and exited 1. Not built: serialising folds, or per-session
suffixes. The gate catches a collision at the time CI runs, not a base that
moves after the last run; a fold should rerun CI after a sibling merges.
