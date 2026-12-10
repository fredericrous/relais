---
status: done
branch: prog/follow-ups/f52-prune-stamp-test-flake
repos: [relais]
adrs: []
ticket: relais:follow-ups/f52-prune-stamp-test-flake
plan-id: p-01M9FNXBWEHBG2ZNX4Y7XYD0GK
---
# Prune stamp test: inherited lock, not the clock

## Review panel

👉 **Decide:** none — approve if waiting out the inherited lock copy, not pinning the clock, ends the flake.

📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (ticket session).

**Changed by review:** repro `#[ignore]`d, run alone; child closes its pipe ends and a drop guard releases it; last call made while the child is paused.

**Verdicts:** round 1 4 approve-with-changes; round 2 backend, unix approve, tui, lang:rust approve-with-changes; 5 carried; words 693 → 828 (×1.19); remove 0, merge 0.

📄 Full reviews: [2026-12-10-prune-stamp-test-flake.reviews.md](2026-12-10-prune-stamp-test-flake.reviews.md)

## Picture

```
 test thread A (stamp test)          test thread B (any spawning test)
   auto_prune #1: lock fd ----fork--> child: copy of lock fd
   drop lock (close A's fd)            ... loaded host: exec late ...
   auto_prune #3 (+25 h):
     try_lock -> Held   <- flake       exec: copy closed, lock free
   fix: retry while Held, 20 ms steps, up to 5 s
```

The picture shows why the third call sees its own released lock as held,
and where the retry waits the window out.

## Goal

`prune::tests::the_stamp_is_written_before_deleting_and_throttles_the_next_prune`
fails under host load and passes alone. The ticket asks whether it depends on
wall-clock timing. It does not: the failure is the third `auto_prune` call
(`assertion failed: matches!(third, AutoPrune::Ran(_))`, run
`run-661e9f19f9766-f95c` attempt 1 cmd 6, and the two occurrences recorded in
`docs/plans/2026-11-26-one-shared-state-per-command.md`). With
`later = now + 25 h`, the stamp cannot read fresh, and an `Err` would panic in
`unwrap`, so the call returned `Held`: its own `runs-prune.lock` still read as
held after the first call dropped it.

`LockFile`'s doc names the mechanism: `flock` belongs to the open file
description, and `fork` copies it. Another test in the same `cargo test`
process that spawns a child while the first call holds the lock gives that
child a copy of the descriptor until it execs. Under load, fork-to-exec
stretches, and the third call, which takes the lock again, finds it held. The
coordinator and `LockFile` tests already wait this window out
(`elect_within`, `acquire_within`); this test does not.

## Non-goals

- Unlocking explicitly in `LockFile`'s `Drop` (`flock(LOCK_UN)`). It would
  close the window for every holder, but it changes the contract of a
  `greenlift-core` primitive every crate shares; it goes to the inbox as a
  follow-up, not into this ticket.
- Any change to `auto_prune` itself: in production a spurious `Held` skips
  one prune, which the next command retries.

## Code review

- relais: backend, lang:rust, unix (tui left out: a test-only change, no command, flag or output changes)

## Behaviour

1. A deterministic repro test, in `prune.rs`'s tests:
   `a_lock_copy_held_by_a_forked_child_reads_as_held`, `#[cfg(unix)]`
   (`pre_exec` is unix-only) and `#[ignore]`d, so it runs only
   alone in its own process: its paused child copies every descriptor in the
   test binary, other tests' locks included. Inside the first call's `apply`
   closure (the lock is held there), a helper thread spawns `true` with a
   `pre_exec` hook. The hook closes its copies of the ready pipe's read end
   and the release pipe's write end, writes one byte to the ready pipe, then
   blocks in `read` on the release pipe; it calls only `close`, `write` and
   `read`, which are async-signal-safe. Both pipes are close-on-exec. The
   closure waits for the byte on a reader thread, `recv_timeout` at most
   10 s, failing the test by name. The next `auto_prune`, with a stale stamp, must return `Held`: this
   pins the mechanism. Then, with the child still paused, a second thread
   writes the release byte after 500 ms, and the following call, through
   the helper, must return `Ran`; made once without the helper it returns
   `Held`. The parent's release write end lives in a drop guard, so a
   failing assert gives the child its byte (or EOF) and the run reports the
   panic instead of hanging. The child holds the copied descriptors for
   milliseconds, not an ordinary fork's microseconds, which is why it runs
   alone. The helper thread's `Command::status` reaps the child.
2. The fix: the stamp test's third call goes through a helper,
   `past_held(patience, call)`, that retries while the call returns `Held`,
   every 20 ms up to 5 s, as `acquire_within` does. Retrying is safe:
   `Held` returns before the stamp is written.
3. The asserts print the variant (`{third:?}`), so a future failure names it.

## Phases

- [x] Phase 1: the repro test, the helper and the stamp test's retry, in
  `crates/relais/src/prune.rs`; the ticket's Resolution closes it in the
  same change.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| repro red without the helper | the repro's last call made once, no `past_held`, run alone with `prune::tests::a_lock_copy_held_by_a_forked_child_reads_as_held -- --ignored --exact` (`running 1 test`) | fails with `Held` | `running 1 test`, FAILED: `assertion failed`, `Held` (0.23 s) |
| repro green with the helper | `cargo test -p relais --lib prune::tests::a_lock_copy_held_by_a_forked_child_reads_as_held -- --ignored --exact`, alone | `running 1 test`, `1 passed` (0 tests run is a failure); mid-test `Held`, last call `Ran` | `running 1 test`, `1 passed` (0.64 s) |
| module green | `cargo test -p relais --lib prune::` through `greengate slot run` | all pass | 14 passed, 1 ignored, 0 failed |
| loop through the slot | the stamp test and the repro (alone) 50 times each through the slot | 50 passes each, no `true` left (`pgrep -x true` empty) | stamp 50/50, repro 50/50 (each asserts the child exited 0); `pgrep -x true` empty |
| clippy, fmt | `cargo clippy -p relais --all-targets -- -D warnings`, `cargo fmt -p relais --check` | exit 0 | clippy exit 0, fmt exit 0; the commit gate's module-cycles check exit 0 |

## Decision log

- 2026-12-10: the ticket's hypothesis (the clock) is ruled out by
  elimination of the third call's other outcomes; the fix waits out the
  lock window in the test, matching the existing `acquire_within` pattern.
- 2026-12-10: the commit gate's module-cycles check allows `libc::` only in
  `procs.rs`, tests included, so the repro uses `std::io::pipe`
  (close-on-exec) and `File::from_raw_fd` instead of `libc`, and waits for
  the fork byte with `recv_timeout` instead of `poll`. The release delay is
  500 ms (carried backend low). The `LockFile` unlock-on-drop follow-up went
  to the inbox.

## Implementation review

- implementation-review (opus): approve-with-changes, 2 blocking `let _` discards fixed; plan record fixed; delta approve-with-changes; 45k+28k, 61+34 s.
- implementation-review delta 6, SAFETY comment wrap: deliberate: `cargo fmt --check` accepts it, a rewrap would only move the reviewed tree.
- backend (sonnet): approve; low (the ignored repro has no CI runner) noted in the inbox follow-up; 37k, 34 s.
- lang:rust (sonnet): approve; lows fixed (`read_exact`, `OnceCell`); 48k, 50 s.
- unix (sonnet): approve-with-changes, fd-reuse low fixed (child ends owned by the spawner thread); delta approve; 48k+17k, 39+13 s.

## Outcome

Not the clock: the third prune found its own released lock held by a
descriptor copy another test's forked child kept until exec. The stamp test
now waits that window out (`past_held`), and an ignored repro pins the
mechanism (red without the wait, green with it, 50/50).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=552b840ce52e -->
