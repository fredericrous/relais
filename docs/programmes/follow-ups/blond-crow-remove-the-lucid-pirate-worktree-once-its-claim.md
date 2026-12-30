+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# remove the lucid-pirate worktree once its claim ends

## Question

The worktree `relais-wt-lucid-pirate` (branch
`prog/follow-ups/lucid-pirate-repair-red-main-test-windows-latest-since-8a02a6`)
is still on disk. Its PR #1694 is merged and the ticket reads closed on
origin/main. The session that owns it was live when the ticket closed, so the
worktree was left in place. Its tree is clean and merged. Once no session holds
its claim, remove it.

## Look at

- `greenbelay board --repo relais`: confirm no live session holds the worktree.
- `git -C <relais checkout> worktree list`: the worktree and its branch.

## Answer looks like

- `relais-wt-lucid-pirate` is gone from `git worktree list`, and its merged
  branch is deleted locally.
- No other worktree is touched.

