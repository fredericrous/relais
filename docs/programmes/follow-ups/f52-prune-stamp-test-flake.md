+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The prune stamp test flakes under host load

## Question

`prune::tests::the_stamp_is_written_before_deleting_and_throttles_the_next_prune` flaked twice under host load in an-t29's run (2026-11-26) and passes alone. Does it depend on wall-clock timing that a loaded host stretches?

## Look at

- `crates/relais/src/prune/` tests: the stamp and throttle test.

## Answer looks like

A repro under load (run through `greengate slot run`) that goes red, then a fix that pins the clock; or a Resolution that says why it cannot reproduce.

## Resolution

gist: not the clock: the third prune found its own released lock held by a descriptor copy another test's forked child kept until exec; the test now waits that window out.

The failure is the third `auto_prune` call (`assertion failed: matches!(third, AutoPrune::Ran(_))`, run `run-661e9f19f9766-f95c`). With `later = now + 25 h` the stamp cannot read fresh, and an `Err` would panic in `unwrap`, so the call returned `Held`. `flock` belongs to the open file description and `fork` copies it: a child another test in the same `cargo test` process forks while the first call holds `runs-prune.lock` keeps a copy until it execs, and a loaded host stretches that window (the caveat on `LockFile` in `crates/greenlift-core/src/procs.rs`).

- Repro: `prune::tests::a_lock_copy_held_by_a_forked_child_reads_as_held` (`#[ignore]`d, run alone with `--ignored --exact`) pauses a forked child before exec while the prune holds its lock. The next prune reads `Held`; made once after the release, the last call fails with `Held`, and through the retry it passes (50 of 50).
- Fix: the stamp test's third call retries while `Held`, every 20 ms up to 5 s, as `acquire_within` and `elect_within` already do. `Held` returns before the stamp is written, so a retry repeats nothing. 50 of 50 through the slot.
- Plan: `docs/plans/2026-12-10-prune-stamp-test-flake.md`.
- Follow-up, not taken: unlocking explicitly (`flock(LOCK_UN)`) in `LockFile`'s `Drop` would close the window for every holder, at the cost of changing a shared primitive's contract.
