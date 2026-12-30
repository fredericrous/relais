+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a second Ctrl-C within the 1 s grace leaves a SIGTERM-ignoring git running

## Question

Found by primal-kelp (greenlift PR #1721). `Runner::read` sends SIGTERM to git's process group, then SIGKILL 1 s later. A second Ctrl-C within that grace kills the pass before the SIGKILL is sent, so a `git` that ignores SIGTERM survives the drive. Should the second signal send the SIGKILL at once (or the pass finish its grace first)? Fix it and test it with a fake `git` that ignores SIGTERM.

## Look at

- Runner::read in programme/reap.rs and its 1 s SIGKILL grace; the drive signal handling; greenlift PR #1721

## Answer looks like

A test sends two signals 100 ms apart while a SIGTERM-ignoring fake `git` hangs, and asserts nothing is left running when the drive exits.

## Resolution

gist: a second interrupt during a cancelled git read's SIGTERM grace now sends the SIGKILL at once, so a SIGTERM-ignoring git never outlives the drive.

Decision: the second signal kills the child group at once (decided-by: agent (ADR-0080)). `interrupt::defer` no longer resets its handler; it counts signals and, with no read alive, re-raises the second one as before. `run_read_with_timeout` holds a `reading()` guard and `terminate_and_wait` ends its grace on `second_asked()`. Test: `a_second_sigint_in_the_grace_kills_a_git_that_ignores_sigterm` (two SIGINTs 100 ms apart; red on the old code, green now).

Not covered: a subprocess test of the re-raise branch (a second signal with no read alive still kills the process); filed by the fold.
