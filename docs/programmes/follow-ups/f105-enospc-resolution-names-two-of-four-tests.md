+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# t43's Resolution names two of its four drive tests

## Question

Filed from t43's review nits (`fleet-orchestrator`, 2026-12-12, PR #916). The Resolution in [t43](../fleet-orchestrator/t43-enospc-launch-spends-no-attempt.md) lists two of the four drive tests in `tests/programme_drive.rs` that cover a run dying of a full disk, and the review's last nit is that it omits the fourth. The stderr match is also loose: any `ENOSPC` in a run's stderr file counts as a full disk. The session accepted that, since a run it misreads is bounded by `NETWORK_RETRIES_MAX`. Should the Resolution name all four tests, and should the stderr match stay as it is?

## Look at

- t43's Resolution and the four tests in `tests/programme_drive.rs` whose names mention a full disk or ENOSPC.
- `launch::disk_full` in `crates/relais/src/programme/launch.rs`: the match on the result and stderr files.

## Answer looks like

The t43 Resolution names all four tests. The stderr match is either kept with a Resolution line that says why it is loose, or narrowed to the text the launcher writes on a full disk.

## Resolution

gist: t43's Resolution now names all four tests; the stderr match stays loose, with a line saying why.

The four: `a_run_that_dies_of_a_full_disk_keeps_its_attempt_count`,
`a_disk_full_hold_is_recorded_once_as_disk_low_and_spends_nothing`,
`a_run_that_fails_for_another_cause_still_spends_its_attempt` and the unit test
`a_full_disk_text_is_disk_full_and_nothing_else_is`. `launch::disk_full` is not
narrowed: the launcher writes no full-disk text of its own to match, and a
misread run is bounded by `NETWORK_RETRIES_MAX`.
