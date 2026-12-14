+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The native stop test passes on windows-latest, not only on macOS

## Question

[f145](f145-windows-stop-acknowledgement-flake.md) raised the never-acknowledged
stop test's spawn wait from 1 s to 30 s and capped its wall time at 5 s (PR 1038).
Its Resolution says the test was not run on `windows-latest`, so the flake is not
confirmed gone there. Does
`runner::tests::native::a_stop_that_is_never_acknowledged_ends_lost_with_no_second_attempt`
pass on `windows-latest` in repeated runs?

## Look at

- `.github/workflows/ci.yaml`, the Windows leg: how it runs the relais tests
  and whether a branch push or `workflow_dispatch` reaches it.
- `crates/relais/src/runner/tests/native.rs`, the test and its
  `max_wall_seconds = 5` line.
- f145's Resolution, for what changed and what was measured on macOS.

## Answer looks like

The test passes in at least three runs on `windows-latest`, each read from the
run's `conclusion`, with its run ids. Or a run fails, and the failure's
`native_spawn_missing` or wall-time message names the next cause to file.
