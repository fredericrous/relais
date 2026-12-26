+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The in-place marker refusal misses linked worktrees

## Question

The in-place marker refusal (relais run in a linked worktree) does not look under linked worktrees' git directories, and it treats an unreadable marker directory as having no markers. Make it search each linked worktree's git directory and refuse when a marker directory cannot be read.

## Answer looks like

- A test for each case, failing before the fix and passing after.
