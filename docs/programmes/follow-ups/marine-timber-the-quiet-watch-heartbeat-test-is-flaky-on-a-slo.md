+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The quiet watch heartbeat test is flaky on a slow mac

## Question

`quiet_watch::a_heartbeat_arrives_within_six_seconds` failed on
`test (macos-15-intel)` on `main` (2026-12-25): the second heartbeat did not
arrive within 6 s. The beat's interval is 5 s, so a runner that is one second
late fails the test. Can the test show the interval without a limit on real
time that a slow runner can miss?

## Look at

- `crates/relais/tests/it/quiet_watch.rs:213`, the test; line 221 failed.
- `HEARTBEAT` in `crates/relais/src/quiet.rs`.
- CI run 51847590796, job 160292715956.

## Answer looks like

- The cause, shown by a run that fails every time under a forced delay or load,
  or a written account of what was tried.
- A fix that removes the race. A longer limit or a retry is not enough.
- 50 runs in a row pass under load, and the test is no slower.
