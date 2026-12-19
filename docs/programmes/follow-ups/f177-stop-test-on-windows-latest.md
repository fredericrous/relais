+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the never-acknowledged stop test passes on windows-latest in 4 of 4 runs of main after PR 1038; no next cause to file.

Main's push runs reach the Windows leg (`plan` runs every platform on main).
Each job log prints
`test runner::tests::native::a_stop_that_is_never_acknowledged_ends_lost_with_no_second_attempt ... ok`
and its `test (windows-latest)` job concluded `success`:

| CI run | windows-latest job | conclusion |
|---|---|---|
| 50414519106 | 155549120066 | success |
| 50413070963 | 155544199382 | success |
| 50409199720 | 155531151556 | success |
| 50405500934 | 155518622263 | success |

The sibling `a_stop_never_acknowledged_ends_at_the_wall_time_not_the_spawn_wait`
also passed in the first job. The flake of f145 is not seen again after the
5 s wall cap.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f177-stop-test-on-windows-latest.md
