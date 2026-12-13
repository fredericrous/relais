+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The disk_low suffix in start_failed has no test

## Question

Filed from f104's Resolution (`follow-ups`, 2026-12-13, PR #931). The refactor that cut `start_run` below 100 lines moved the failed-spawn restore and warning into `start_failed` in `crates/relais/src/cli/programme/drive.rs`, and the text `(disk_low: the attempt is kept)` moved with it unchanged. No new test covers that suffix. Should a test pin it, so a later edit to the failed-spawn path cannot drop it silently?

## Look at

- `start_failed` in `crates/relais/src/cli/programme/drive.rs`: the branch that appends `(disk_low: the attempt is kept)` to the warning.
- The drive integration tests in `tests/programme_drive.rs` whose names mention a full disk, and the existing `disk_low` hold tests as the pattern to follow.

## Answer looks like

A test drives a failed spawn with a full disk and asserts the warning ends with `(disk_low: the attempt is kept)`, and that the attempt is restored. The test fails if the suffix is removed. No behaviour change.

## Resolution

Open.
