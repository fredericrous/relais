+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Relaunch SIGINT tests need the signal reset a detached run requires

## Question


`an_interrupt_during_the_wait_for_the_starts_lock_exits_130`
(`crates/relais/tests/programme_relaunch.rs:715`) fails every time when SIGINT
is inherited ignored, as in a detached run. It needs the same signal reset as
`programme_repos.rs`. `crates/relais/tests/it/programme_file_inbox.rs:327` also
sends SIGINT and should be checked. From cool-heron (PR #1412).

Four more fail the same way when SIGINT is inherited ignored, from the full
run of PR #1470 (jaunty-orbit). Each needs the same reset: pass in the
foreground, fail detached.

- `a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock`
- `a_signal_after_the_reservation_still_writes_the_ticket_and_exits_130_or_143`
- `a_signal_stops_the_waiting_only_and_prints_the_rerun_line`
- `an_interrupt_during_the_wait_for_the_starts_lock_exits_130` (the one above)

## Look at

- `crates/relais/tests/programme_repos.rs`, the reset.
- The two tests named above.

## Answer looks like

Both tests pass when the run inherits SIGINT ignored.
