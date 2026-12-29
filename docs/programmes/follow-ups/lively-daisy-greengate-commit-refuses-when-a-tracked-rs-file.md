+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# greengate commit refuses when a tracked .rs file has unstaged edits

## Question

`greengate commit` refused with "could not set the unstaged changes aside" when
committing a new plan file while a tracked `.rs` file had unstaged edits. It
passed once those edits were set aside by hand. What makes greengate fail to set
the unstaged changes aside, and why only when a `.rs` file is among them?

## Look at

- greengate's commit path: where it sets unstaged changes aside before the
  commit and where "could not set the unstaged changes aside" is raised.
- Reproduce in a scratch worktree: a new plan file staged, one tracked `.rs`
  file with unstaged edits, then `greengate commit`.

## Answer looks like

A reproduction, the cause named from the code, and a fix with a regression test
that commits a new file while a tracked `.rs` file has unstaged edits.

Filed by the fold of sunny-hazel (PR #1636), from its leftovers.
