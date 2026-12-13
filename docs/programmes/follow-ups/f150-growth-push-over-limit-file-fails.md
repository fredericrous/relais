+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Check that a push adding lines to an over-limit file still fails

## Question

Filed from f88's Resolution (PR #868, 2026-12-12). f88 states that a push
which adds lines to an over-limit file still fails, through the 33-file
ratchet and the `size --staged` growth check. Its session did not run that
case. Does it fail as stated, and with what output?

## Look at

- f88's Resolution, and the ratchet and staged-growth checks of the
  `greenspotter-size-tree` gate in the greengate config
- In a throwaway worktree from origin/main, add a line to one of the 13
  waived files and run the gate's push path

## Answer looks like

A Resolution that shows the push red on that growth, with the command and
its output; or a finding that the growth passes, with the gate change or
waiver it needs filed in the repository that owns the gate.
