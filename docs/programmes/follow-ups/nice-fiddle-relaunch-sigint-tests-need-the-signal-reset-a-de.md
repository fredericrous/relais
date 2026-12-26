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

## Look at

- `crates/relais/tests/programme_repos.rs`, the reset.
- The two tests named above.

## Answer looks like

Both tests pass when the run inherits SIGINT ignored.
