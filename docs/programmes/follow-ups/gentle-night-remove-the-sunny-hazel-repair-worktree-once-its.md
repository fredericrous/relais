+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# remove the sunny-hazel repair worktree once its session ends

## Question

The worktree `relais-wt-sunny-hazel` (branch
`prog/follow-ups/sunny-hazel-repair-red-main-lint-set-origin-reads-wall-never`)
is still on disk, because its ticket claim was live until its session ended.
PR #1636 is merged and the ticket reads closed on origin/main. Once the claim is
released, can its worktree be removed?

## Look at

- `git worktree list` in the relais checkout: the entry for `relais-wt-sunny-hazel`.
- The claim for sunny-hazel: it should be released now that its session has ended.

## Answer looks like

The worktree removed with `git worktree remove` (and its branch deleted if merged),
with `git worktree list` no longer showing it. Remove only when the worktree is
clean and the branch is merged; a dirty worktree is held, not forced.

Filed by the fold of sunny-hazel (PR #1636), from its leftovers.
