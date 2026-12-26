+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the reads that order a drive round share the pass's 300 s wall, a third of it per repository; a cut repository is skipped and named.

They share a deadline: `drive --all` gives each repository the smaller of a third of
`GREENLIFT_DRIVE_READS_WALL_SECS` and what the round has left. Past it the round does not
fail: the cut repository (and any never started) is one `cannot drive … timed out after <n> s
of git reads ordering the round` line, the maps already read still run, and `drive` exits 1.
decided-by: agent (ADR-0080). Plan: docs/plans/2026-12-26-round-order-reads-have-a-deadline.md.
Runs: run-6638ebbf3c537-413d (`budget_exhausted`; its candidate applied by hand).

Not covered: the `git remote get-url origin` reads that resolve checkout names have a wall
each and none in sum.
