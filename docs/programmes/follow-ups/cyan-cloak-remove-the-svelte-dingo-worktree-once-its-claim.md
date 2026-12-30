+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# remove the svelte-dingo worktree once its claim ends

## Question

`relais-wt-svelte-dingo` (4.9 GB, clean and merged) is still on disk. Its ticket
session could not remove it, because `worktree finish` counts the live session as
the owner (see tasty-dahlia). Once the claim ends, the drive should remove it.

## Look at

- `relais-wt-svelte-dingo` at `/private/tmp/relais-wt-svelte-dingo` or the
  path `git worktree list` gives for it.
- tasty-dahlia, which fixes the owner check.

## Answer looks like

`git worktree list` no longer shows `relais-wt-svelte-dingo`, and the disk it
held is free.
