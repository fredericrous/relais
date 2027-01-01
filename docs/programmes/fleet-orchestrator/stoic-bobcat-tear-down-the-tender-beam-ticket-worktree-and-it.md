+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# tear down the tender-beam ticket worktree and its local prog branch

## Question

Filed from the answer of [tender-beam](tender-beam-the-dry-run-salvage-test-asserts-the-claim-of-t1.md)
(greenlift PR #1911, merged as 1c9298d17c). Its answer left the worktree
`relais-wt-tender-beam` and the local branch
`prog/fleet-orchestrator/tender-beam-the-dry-run-salvage-test-asserts-the-claim-of-t1`
in place. Remove the worktree and delete the local branch.

## Look at

- `git worktree list` (find the repository that holds `relais-wt-tender-beam`).
- Before removing: the worktree is clean, and its commits are on origin/main.
- Remove the worktree with `git worktree remove`, then delete the local branch
  with `git branch -d` (use `-D` only after the merged check above shows it is
  merged into origin/main).

## Answer looks like

`git worktree list` no longer shows `relais-wt-tender-beam`, and the local
`prog/...tender-beam...` branch is gone.
