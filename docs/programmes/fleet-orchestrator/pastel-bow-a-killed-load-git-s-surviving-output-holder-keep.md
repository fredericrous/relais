+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a killed load git's surviving output holder keeps greenlift waiting through Ctrl-C

## Question

From brisk-lens (greenlift PR #1850), not reproduced: after a load `git` is
killed, a surviving process that still holds its output pipe can keep greenlift
waiting up to 10 s (15 s when `git` was given input), and Ctrl-C does not end
that wait. Reproduce it with a fake `git` whose child keeps stdout open, then
make the output drain end on a second signal (or on the kill), and test it.

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: the output drain shared by
  every child process, and its 10 s / 15 s bounds.
- greenlift `crates/greenlift/tests/programme_drive.rs`: the three
  `a_second_ctrl_c_*` tests from brisk-lens.

## Answer looks like

A pseudo-terminal test in which a killed `git` leaves a child holding its
output, a second Ctrl-C ends greenlift promptly, and the test passes.
