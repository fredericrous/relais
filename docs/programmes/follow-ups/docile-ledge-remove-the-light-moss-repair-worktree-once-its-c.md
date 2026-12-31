+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# remove the light-moss repair worktree once its claim ends

## Question

The worktree `relais-wt-light-moss` (branch of ticket light-moss, repair red main
test ubuntu-latest since 8d20b1c) is still on disk, because its ticket claim was
live until its session ended. PR #1797 is merged and the ticket reads closed on
origin/main. Once the claim is released, can its worktree be removed?

## Look at

- `git worktree list` in the relais checkout: the entry for `relais-wt-light-moss`.
- The claim for light-moss: it should be released now that its session has ended.

## Answer looks like

The worktree removed with `git worktree remove` (and its branch deleted if merged),
with `git worktree list` no longer showing it. Remove only when the worktree is
clean and the branch is merged; a dirty worktree is held, not forced.

Filed by the fold of light-moss (PR #1797), from its leftovers.
