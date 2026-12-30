+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a launch record maps to a process state in its own function with a unit test

## Question

From jade-grouse (greenlift PR #1634): in `crates/greenlift/src/cli/native/lease_fence.rs` (around lines 182–189) the mapping from a launch record to a process state is inline. Move it into its own function and add a unit test for it.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.

## Resolution

gist: the launch-record-to-process mapping is `process_of` in lease_fence.rs, with injected probes and a unit test over its four arms.

`process_of(record, alive, tty)` holds what was the inline closure in
`command`; `command` passes `procs::same_process` and `session_state::has_tty`.
`a_record_maps_to_its_process_state` covers no pid, a pid now another process,
an unreadable terminal, and a terminal read as true and false, with a `Some`
start time passed through to `alive`. Two mutations (an unreadable terminal
read as gone; `None` passed as the start time) each fail it. Plan:
`docs/plans/2026-12-30-launch-record-process-state.md`.
