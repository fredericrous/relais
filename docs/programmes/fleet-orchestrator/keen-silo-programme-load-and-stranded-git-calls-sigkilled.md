+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# programme load and stranded git calls SIGKILLed on first signal may leave lock files

## Question

From the review of greenlift PR #1809 (placid-bat), not reproduced: the programme
load's `git` calls and `stranded`'s fetch are SIGKILLed on the first signal. A
kill in the middle of a git write could leave a lock file behind. Reproduce it
on a scratch repository, and either show that git recovers cleanly or change the
kill to a graceful stop for the writing calls.

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: the kill on the first signal.
- The programme load's git calls and `stranded`'s fetch.

## Answer looks like

A recorded result: either a test showing no stale lock after a kill mid-write,
or a change that avoids the stale lock and a test for it.
