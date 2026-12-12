+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The dispatching-session host-slot test fails under load

## Question

Filed from f54's Resolution and two relais inbox entries.
`verify::heavy::tests::host_slots::the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can`
fails under host load:
- 2026-12-09 (session 5fea27d5): failed on CI's `test (macos-latest)` leg on
  a docs-only PR (#763, run 48189479075). The failure was at
  `heavy/tests.rs:1767`: `position 0, wanted 2`.
- 2026-12-10 (session aca9ab19): red at `tests.rs:1794` in 6 of 8 baseline
  runs and in 8 of 16 runs after the f54 fix. Each run was a direct
  `verify::heavy` run, 4 at a time beside 6 `yes` burners, under f54's
  repro harness.

The failure depends on load, and its cause is not f48's env cause. What does
the test race, and how does it wait on that event instead?

## Look at

- `crates/greenlift-verify/src/verify/heavy/tests.rs`, the `host_slots`
  module, `the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can`.
- [f54](f54-heavy-setup-slot-test-flake.md): its Resolution has the repro
  harness, and its cause (a sibling's forked child holds a released slot
  flock until it execs) may be the same one here.

## Answer looks like

A repro on a loaded host that goes red, then a fix that waits on the event it
raced. Afterwards the test passes in 16 runs under f54's harness, with no
assertion loosened. Or a Resolution says why it cannot be reproduced.
