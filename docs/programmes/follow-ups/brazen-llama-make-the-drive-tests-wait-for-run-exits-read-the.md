+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# make the drive tests' wait_for_run_exits read the exit status

## Question

The drive tests' helper `wait_for_run_exits`
(`crates/greenlift/tests/programme_drive.rs:308`) treats any non-empty
`.exit` file as a finished run, instead of reading the exit status. The
launcher creates each `.exit` file empty before the session starts, which is
the race fixed by PR #1796 in `wait_for_results`. There is no sign that this
helper causes flakes. Make it read the status with `record::read_exit`, as
`wait_for_results` now does, so the two helpers agree.

## Look at

- `crates/greenlift/tests/programme_drive.rs:308` (`wait_for_run_exits`) and
  `wait_for_results` beside it, as changed by PR #1796 (merge c9d2654dcc).
- `record::read_exit` and `record::launches_dir` in the product crate.

## Answer looks like

`wait_for_run_exits` counts only `.exit` files that hold an exit status, using
`record::read_exit`. `cargo test -p greenlift --test programme_drive` passes
all tests, and `cargo clippy -p greenlift --tests` is clean.

## Resolution

