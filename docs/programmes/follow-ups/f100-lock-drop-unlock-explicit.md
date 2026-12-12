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

gist: `LockFile` unlocks explicitly at drop (`flock(LOCK_UN)` on Unix, `UnlockFile` on Windows), so a fork-copied descriptor no longer holds the lock until exec.

- `impl Drop for LockFile` calls `imp::unlock` while the file is still open; errors are ignored (the close that follows releases anyway). The `LockFile` docs are rewritten, and the Windows byte range is one shared constant.
- The `#[ignore]` repro is renamed `a_lock_copy_held_by_a_forked_child_does_not_block_prune_after_drop` and now passes with the child still paused, without its retry or release. A non-ignored test (`drop_releases_the_lock_while_a_descriptor_copy_is_open`, a `dup` as the fork copy) covers it in the normal suite.
- No `try_acquire` caller changed: none keeps a lock alive through a duplicated or inherited descriptor (no `forget`, `into_raw_fd` or `try_clone`; spawns are close-on-exec). The retry notes in `notify/tests.rs` and `claim/store.rs` stay valid as a guard for a lock held by another process.
- Windows compile not run locally (no msvc target installed); left to CI.
- Plan: `docs/plans/2026-12-12-lockfile-drop-unlocks-explicitly.md`.
