+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A claim cut from a merge's second-parent commit reads as merged

## Question

Filed from [f82](f82-merge-commit-prog-branch-holds-ticket.md)'s Resolution. `branch_is_merged` (`crates/relais/src/programme/load.rs`) releases a `prog/` branch with no commit of its own when its tip is on main but off main's first-parent history, the shape a merge-commit merge leaves. A fresh claim cut from a commit that came into main as a merge's second parent has the same shape, so it reads as merged and its ticket is released while the session works. The `holds-until:` comment on `branch_is_merged` names only the fast-forward limit. The backend review of f82 rated this low severity.

Should the code guard it (for example, also require that no live claim or worktree exists for the ticket), or should the comment and SPEC "Standing" name the limit?

## Look at

- `load.rs` `branch_is_merged` and its `holds-until:` comment.
- f82's test `a_prog_branch_merged_by_merge_commit_holds_no_ticket`.
- SPEC "Standing", which already names the fast-forward limit.

## Answer looks like

Either a merged fix with a test for a claim cut from a second-parent commit, or the comment and SPEC naming the limit. The Resolution says which and why.

## Resolution

gist: duplicate of f147; no guard, the limit is already named in `branch_is_merged`'s `holds-until:` comment and SPEC "Standing"

[f147](f147-merged-branch-second-parent-claim-reads-merged.md) is the same follow-up, filed twice from f82's Resolution, and it landed first: the comment on `branch_is_merged` and SPEC "Standing" both name a fresh claim cut from a merge's second-parent commit. A guard needs claims or worktrees, which the loader does not read, and git alone cannot tell such a claim from a merge-commit merge. Claims are cut from the default branch's tip, so the case is rare. Nothing changed here.
