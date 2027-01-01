+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: after greenlift killed a child, a second Ctrl-C or SIGTERM ends the wait
for output a surviving descendant still holds, instead of up to 10 s (15 s with
stdin).

Reproduced: a fake `git` stuck on `for-each-ref` leaves a `setpgrp` child
holding stdout and stderr; without the fix the drive did not exit within 10 s
of the second Ctrl-C. `crates/greenlift-core/src/procs.rs` now waits for each
pipe's reader in short steps and, when greenlift killed the child (a cancel or
the wall), stops on `interrupt::second_asked()`; a cut output is
`Captured::Partial` naming the second signal. A child that ended by itself is
drained as before. The new pseudo-terminal test
`a_second_ctrl_c_ends_the_wait_for_a_killed_read_s_output` in `crates/greenlift/tests/programme_drive.rs` exits 130
about 150 ms after the second Ctrl-C (20 of 20 runs); unit tests cover
`collect` and `prompt_delivered`. Plan:
`docs/plans/2027-01-01-second-signal-ends-output-drain.md`.
