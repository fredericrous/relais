+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `LockFile` drop does not unlock: a fork-copied descriptor holds the lock until exec

## Question

Filed from f52 (#806), whose Resolution left this as "Follow-up, not taken". `flock` belongs to the open file description and `fork` copies it, so a child that another test forks while a prune holds `runs-prune.lock` keeps a copy of the lock until it execs. Should `LockFile` add a `Drop` that unlocks explicitly (`flock(LOCK_UN)`), so that every holder releases at drop, not at the last copy's close? That would close the window for all holders, at the cost of changing a shared primitive's contract. There is no `Drop` impl today: the lock is released when the `File` closes.

## Look at

- `crates/greenlift-core/src/procs.rs`: `LockFile` (its doc comment names the fork-copy window and says election covers it by retrying). Windows has no fork-copy window, so a matching `UnlockFile` there would be for consistency, not for this bug.
- `crates/relais/src/prune.rs`: the `#[ignore]` repro `a_lock_copy_held_by_a_forked_child_reads_as_held` (line 1257) named in f52's Resolution.
- `docs/programmes/follow-ups/f01-flaky-end-session-tombstone-test.md`, which hit the same window.

## Answer looks like

Either `LockFile` unlocks explicitly on Unix (and Windows, for one contract), with the repro passing without its retry and every `LockFile` caller (about 15 production `try_acquire` sites, among them `programme/claim/store.rs`, the lock f01 hit) unchanged in behaviour; or a Resolution says why the contract stays as documented and which retry covers the window.

## Resolution

gist: duplicate of f100 (#913), which already made `LockFile` unlock explicitly at drop; no change here.

- f100 was filed from the same f52 follow-up and landed `impl Drop for LockFile` (`flock(LOCK_UN)` on Unix, `UnlockFile` on Windows) and the repro without its retry. Checked on origin/main: `crates/greenlift-core/src/procs.rs` holds the `Drop` impl.
- Nothing left to do for this ticket. See [f100](f100-lock-drop-unlock-explicit.md).
