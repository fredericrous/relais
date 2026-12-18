+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The t43 Resolution names three of its four drive tests

## Question

Filed from [t43](../fleet-orchestrator/t43-enospc-launch-spends-no-attempt.md)'s Resolution. The review's last nit: the Resolution lists three tests, and the change adds four in `crates/relais/tests/programme_drive.rs` (plus a unit test). The one left out is not named. Should the Resolution name all four tests?

## Look at

- t43's Resolution, the "Tests" line.
- `crates/relais/tests/programme_drive.rs`: the four ENOSPC tests, by name.

## Answer looks like

The Resolution names each test in `programme_drive.rs` that covers the disk-full path, and the test it omitted is named there with what it checks.
