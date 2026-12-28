+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# remove the pearly-fjord repair worktree once its session ends

## Question

The worktree `relais-wt-pearly-fjord-repair` (branch
`prog/follow-ups/pearly-fjord-repair-red-main-since-aab9cb9c1-lint-test-window`)
is still on disk. Its session ended with `DONE` (PR #1553, merged as
`3c1db8f`), its tree is clean and every commit is merged. `greenbelay worktree
finish` refused to remove it while that session owned it. Remove it, through
`greenbelay worktree finish` or the worktree-sweep, once no live session holds
it; do not use `--steal`.

## Answer looks like

The worktree and its local branch are gone, and `git worktree list` shows no
`relais-wt-pearly-fjord-repair` entry.
