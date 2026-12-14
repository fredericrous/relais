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

gist: no guard; `branch_is_merged`'s `holds-until:` comment and SPEC "Standing" name the second-parent claim limit

A guard needs claims or worktrees, which the loader does not read (f82: a live claim holds its ticket by itself), and git alone cannot tell a fresh claim on a second-parent commit from a merge-commit merge. Claims are cut from the default branch's tip, so the case is rare and costs one early release. Plan `docs/plans/2026-12-14-f147-second-parent-claim-limit.md`.
