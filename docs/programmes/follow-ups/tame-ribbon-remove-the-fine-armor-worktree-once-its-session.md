+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# remove the fine-armor worktree once its session has ended

## Question

The worktree `/Users/fredericrous/Developer/Perso/relais-wt-fine-armor` (branch
`prog/fleet-orchestrator/fine-armor-a-hand-over-past-its-deadline-writes-no-row`)
was kept because its session's claim was still live when PR #1543 merged. Once
that session has ended, remove the worktree.

## Look at

- `git worktree list` in the relais checkout, for that path.
- The fleet claim for the ticket `fine-armor-a-hand-over-past-its-deadline-writes-no-row`.

## Answer looks like

The claim is released or ended, the worktree is removed, and `git worktree list`
no longer shows the path. If the claim is still live, the ticket waits for it.
