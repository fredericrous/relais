+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the tripped-gate drive test fails under extreme load

## Question

Filed from the leftovers of [upbeat-yarn](upbeat-yarn-an-error-that-ends-a-command-escapes-control-cha.md) (greenlift PR #1917, merged as 2f63ed09b2). The test `a_tripped_gate_starts_nothing_and_the_answered_probe_restarts_the_cut_off_tickets` in `programme_drive.rs` failed once while another session's load processes had the host at a load average near 700. At line 5456 the idle line read `Connection refused (1 failed probe)` where `ENOTFOUND (0 failed probes)` is expected. It passed alone afterwards. Low; seen once.

## Look at

- `programme_drive.rs` around line 5456, and the test `a_tripped_gate_starts_nothing_and_the_answered_probe_restarts_the_cut_off_tickets`.
- The probe the idle line reads, and what decides between `Connection refused` and `ENOTFOUND`.

## Answer looks like

The test reads the same idle line whatever the load, because it no longer depends on probe timing. Or a Resolution that shows the race and names the fix.
