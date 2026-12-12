+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `runner::tests::native` fails once under heavy host load

## Question

Filed from the relais inbox: an entry of 2026-12-01 (session 73cfad9a) records one earlier failure of
`a_failure_before_the_publication_leaves_no_selectable_candidate_on_either_path` under load ~40–60. A second
one came on t21's first land attempt (2026-12-10): 2 of 1461 tests failed in `runner::tests::native`, among
them that test, which failed with `sending on a closed channel` instead of the full-disk `Blocked`. The host
ran at load ~40–63. The same tests passed alone and in three full runs of their module (43/43 each). Should
they tolerate host load, so a loaded host does not fail a land?

## Look at

- `crates/relais/src/runner/tests/native.rs`, `a_failure_before_the_publication_leaves_no_selectable_candidate_on_either_path` (line 2530) and the fixed time limits in the module.
- `docs/programmes/relais-modularise/map.md`, Handoff Lessons: "a slot-quiet host is not a quiet host".

## Answer looks like

Each time-limited test in `runner::tests::native` either waits on an event rather than a fixed
time, or its limit scales with the measured load, and it passes at load 60 in a repeated run.
Or a Resolution says why the limit stays fixed and what settles it.

## Resolution

gist: the scripted plugin's loop ended 300 ms after `done`; it now ends on a run-over flag, and the failure-only waits are longer.

**Yes, done.** The `sending on a closed channel` failure came from `run_plugin`
(`crates/relais/src/runner/tests/native.rs`): after the `done` line it waited
only 300 ms for the next line, and a loaded host writes later than that, so
the backend's next write found the channel closed. The loop now ends on a flag
(`over`) that a drop guard sets after the run's last write; it then drains the
queue. Waiting for the wire to close was tried first and was wrong: a worker
thread holds a sender past the run, and six tests waited 30 s. A new test
(`the_scripted_plugin_reads_a_line_written_long_after_done`) writes 500 ms
after `done`. `wait_for` (10 s to 60 s) and the spawn answers of `waits()` and
`timed_out_run_settling` (5 s and 2 s to 30 s) only bound a failure, so they
are longer. The tests that set a short wait on purpose, and
`max_wall_seconds = 3`, are the behaviour under test and stay.

Measured with 48 `yes` processes on 12 cores: three runs of
`cargo test -p relais runner::tests::native`, 44 of 44 each, 126 to 134 s. The
first started at load 22 (the shared host's usual level, so there is no idle
run to compare) and the load rose to 411 by its end; the second and third ran
at 300 to 480. `wait_for`'s failure now panics at the caller's line
(`#[track_caller]`). Plan: `docs/plans/2026-12-12-native-tests-host-load.md`.
