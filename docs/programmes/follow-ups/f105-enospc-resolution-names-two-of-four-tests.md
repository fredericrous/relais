+++
type = "task"
mode = "afk"
status = "open"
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
