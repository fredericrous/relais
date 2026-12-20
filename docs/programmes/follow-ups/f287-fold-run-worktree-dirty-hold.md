+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A fold run's worktree left dirty is not held

## Question

Filed from [f209](f209-dirty-worktree-at-end-is-held.md)'s Resolution (PR #1234). f209 holds and pages an ended ticket session's worktree that keeps real edits, but a fold (event) run's worktree left dirty is not held on dirt. Should the same rule apply to it: junk cleared, real edits kept, `HELD dirty worktree <path>: <n> files` paged once?

## Look at

- f209's Resolution and the lossless pass in `crates/greenlift-programme/src/programme/reap/lossless.rs`.
- How the drive reads an ended event run (f207's launch-end step).

## Answer looks like

A Resolution, and either a test that a dirty ended fold-run worktree is held and paged once, or the reason it should not be.
