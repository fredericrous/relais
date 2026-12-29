+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The git remote get-url reads resolving checkout names have one deadline in sum

## Question


Filed from the leftovers of
[starry-garden](starry-garden-drive-round-reads-have-a-deadline.md)'s session. The
`git remote get-url origin` reads that resolve checkout names each have their own time
limit (20 s each in the test), with none on their total, so a few hung checkouts can
still stall a round before the round-order limit applies. Should those reads share one
deadline in sum, and what does the round do past it?

## Look at

- `crates/greenlift-programme/src/programme/load/origins.rs`: the per-checkout
  `git remote get-url origin` reads and their limit.
- The round-order wall starry-garden added in `drive.rs` (`eligible`).

## Answer looks like

A merged change, with a test using a fake git that hangs on several checkouts, bounding
the total of those reads; past it the round names what was cut on stderr.

## Resolution

gist: origin reads that resolve checkout names are asked once per checkout and share one 30 s wall per command; past it, the drive names the cut checkouts on stderr.

They share one deadline: the gate remembers each checkout's answer (single-flight, keyed by
canonical path) and counts the busy time of every `git remote get-url origin` read, shared with
every budgeted gate made from it; past 30 s no read starts and the resolution fails closed, as
a timeout does. The round does not fail: `drive` prints once, on every way out,
`origin reads stopped at their 30 s wall in sum; timed out: …; not started: …` with a command
to see why. decided-by: agent (ADR-0080). Plan: docs/plans/2026-12-29-origin-reads-share-one-wall.md.

Not covered: the wall is per process, so `claim` and `launch` children each have their own.
