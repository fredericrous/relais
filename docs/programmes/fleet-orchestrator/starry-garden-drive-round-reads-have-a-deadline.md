+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The reads that order a drive round have one deadline in sum

## Question

Filed from the leftovers of [t68](t68-pass-reads-have-a-deadline.md)'s session
(run `run-66372f58579c5-1651a`). t68 gives one map's pass a deadline on its
in-process reads. The reads that order the round before any pass runs
(`eligible`: `programmes_of` and `standings` for every map) have no limit on
their total time, so a slow repository can stall the whole round before the
first map is driven. Should those reads share a deadline, and what does the
round do past it (skip the map that overran, or fail the round)?

## Look at

- `crates/relais/src/cli/programme/drive.rs`: `eligible` and its calls of
  `programmes_of` and `standings`; the deadline t68 adds for a pass's reads.

## Answer looks like

A merged change, with a test, that bounds the round's ordering reads; past the
wall the round prints `timed out after <n> s` on stderr naming what was cut,
and the maps already read still run. The test forces a slow read with a fake
git.

## Handoff

2026-12-26, held. Plan: docs/plans/2026-12-26-round-order-reads-have-a-deadline.md
(panel done). Implementation committed on this branch: run
run-6638ebbf3c537-413d ended `budget_exhausted` in verification (3300 s, with
the check queued for a host slot), so its candidate was applied by hand.
Checked by hand before the rebase on origin/main: clippy on `greenlift`,
`programme_drive` (75 passed), `--lib --bins` (all passed); a host
`drive --all --dry-run` printed no `timed out after` line (stopped in the pass
walk after ten minutes, so no elapsed time for the ordering is recorded).
Next: implementation review with the declared profiles (backend, lang:rust),
Resolution and `status = "closed"`, PR, merge on green.
