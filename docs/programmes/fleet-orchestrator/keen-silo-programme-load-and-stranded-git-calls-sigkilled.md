+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: reproduced; `stranded`'s board fetch was SIGKILLed and left a ref lock, now a guarded read (SIGTERM, 1 s, kill) and tested

Reproduced on a scratch repository (git 2.56.1): a `reference-transaction`
hook held `git fetch origin --prune` at `prepared`. SIGKILL to its process
group left `refs/remotes/origin/master.lock` and the next fetch exited 1
("cannot lock ref … File exists"); SIGTERM left no lock and the next fetch
exited 0. Git removes its lock files on SIGTERM and SIGINT, never on SIGKILL.

Of the calls the ticket names, only `stranded`'s board fetch
(`cli/programme/stranded/repository.rs`, `fn output`) was killed at once on
the first signal. It now runs through `RealProbes.read`, a guarded read. The
load's fetch already had SIGTERM and 2 s; the load's other `git` calls run with
`GIT_OPTIONAL_LOCKS=0` and take no lock (`merge-tree --write-tree` writes
loose objects through renamed temporary files); `stranded`'s step fetch and
the reap's fetches were already guarded reads.
`a_sigint_…` and `a_sigterm_while_the_board_fetch_holds_its_ref_locks_leaves_no_lock`
in `crates/greenlift/tests/programme_stranded.rs` fail on the old code with
the lock named and pass now. Still SIGKILLed, and named in the plan's
Non-goals: a `git` past the 1 s grace, a second signal during it, and the
fetch's 2 min wall.

