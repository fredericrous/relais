+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a ticket session cannot remove its own worktree after its claim is released

## Question

A ticket session's brief tells it to remove its own worktree, but
`worktree finish` counts the live session as the owner even after its claim is
released, so the removal is refused. Seen with the svelte-dingo session, which
left `relais-wt-svelte-dingo` (4.9 GB, clean and merged) on disk. Should
`worktree finish` treat a released claim as no owner, so the session can remove
its worktree?

## Look at

- `worktree finish`, and the owner check it runs before removal.
- The ticket session brief's worktree-removal step.
- `relais-wt-svelte-dingo`, the worktree left on disk.

## Answer looks like

A ticket session whose claim is released removes its own clean, merged worktree
with `worktree finish`, and a test pins it.
