+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a once-only stderr line lost to a closed stderr is said again

## Question

Filed from the leftovers of [shy-walrus](shy-walrus-tick-path-and-stranded-spawn-eprintln-calls-pani.md) (greenlift PR #1891, merged as 89a07c9908); low. A once-only stderr line that a closed stderr swallowed still counts as said, so it is not said again once stderr is open. The backend review raised this and the plan records it as `deliberate`. Decide whether the line should count as said only when its write succeeded; if so, change the once-only helpers on the `programme tick` path to mark a line said after a successful write, with a test.

## Look at

- The once-only say helpers on the tick path in the greenlift crate, and the shy-walrus plan `docs/plans/2027-01-01-tick-survives-closed-stderr.md` where the behaviour is recorded as `deliberate`.

## Answer looks like

Either the once-only lines are marked said only after a write that succeeded (with a closed-stderr test), or the ticket records why the current behaviour stays.

## Resolution

gist: a once-only `programme tick` line lost to a gone stderr reader is said again on the next run

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/linen-brick-a-once-only-stderr-line-lost-to-a-closed-stderr.md

A once-only line is now counted as said only when its write succeeded: the
day's budget warnings, the absent webhook file, the root-session lines under
`watch/roots/`, the drivers the kill switch holds, a refused report and a lost
lease. Closed-stderr tests are in `crates/greenlift/tests/programme_drive.rs`,
`programme_watch.rs` and the fleet unit tests.

Unchanged: marks that also gate a durable record (the line is on record there),
`stranded`'s holds, and the lines said after a session was stopped, whose
marker gates the signal.

Plan: [a lost once-only line is said again](../../plans/2027-01-02-once-only-line-said-on-write.md).
