+++
type = "task"
mode = "afk"
status = "open"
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
