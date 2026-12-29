+++
type = "task"
mode = "afk"
status = "open"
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
