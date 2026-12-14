+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A native stop test fails once on windows-latest with `native_spawn_missing`

## Question

Filed from the Resolution of [f80](f80-held-preview-checked-against-plan.md),
which reported it from PR 851 (run 48790322690): `runner::tests::native::a_stop_that_is_never_acknowledged_ends_lost_with_no_second_attempt`
failed once on `windows-latest` with `native_spawn_missing: no session spawned
it within 1s`, and passed on one re-run. The spawn wait is a fixed 1 s
(`Waits::spawn` in `crates/relais/src/adapter/native.rs`). Is the 1 s limit
too short on a loaded Windows runner, the same shape as
[f92](f92-native-tests-fail-under-host-load.md) and
[f46](f46-windows-timeout-rerun-flake.md)?

## Look at

- `crates/relais/src/runner/tests/native.rs`, the test at line 1910, and its
  use of the spawn wait.
- `crates/relais/src/adapter/native.rs`, `Waits` (line 100): the `spawn` field.
- f92's Resolution: how the other time-limited native tests were settled.

## Answer looks like

Either the test waits on the spawn event rather than a fixed 1 s, or its limit
scales with the runner, and it passes in repeated runs on `windows-latest`.
Or a Resolution says why the 1 s stays fixed and what settles it.

## Resolution

gist: the test's 1 s spawn wait was a failure-only bound; it is now 30 s, as f92 set the others.

**Yes, too short.** `a_stop_that_is_never_acknowledged_ends_lost_with_no_second_attempt`
set `Waits::spawn` to 1 s, but the spawn is not what it tests (the scripted
plugin answers it from its own thread, and the test expects a spawn followed by
`stop_unacknowledged`). Only a failure reaches the bound, so a loaded
`windows-latest` runner could only flake it into `native_spawn_missing`. It is
now 30 s, like the other failure-only spawn waits f92 raised, and the
test's wall time is 5 s so the unacknowledged stop still ends at once (the stop's
grace is the spawn wait, capped by the wall); the 600 ms spawn
test keeps its short wait because the time is what it tests. Not run on
Windows: the shape matches f92 and f46. Plan:
`docs/plans/2026-12-14-windows-stop-ack-flake.md`.
