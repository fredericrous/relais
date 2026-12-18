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

gist: duplicate of [f145](f145-windows-stop-acknowledgement-flake.md), which fixed the spawn wait (PR 1038); the Windows run it did not do is filed as f177.

Same question as f145, filed twice (renumbered in c96b820d7). Closed here
without a second plan: f145's Resolution answers it, and the one thing
still unverified, a passing run on `windows-latest`, is [f177](f177-stop-test-on-windows-latest.md).
