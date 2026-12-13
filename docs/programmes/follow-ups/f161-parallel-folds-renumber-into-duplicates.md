+++
type = "task"
mode = "afk"
status = "open"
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
