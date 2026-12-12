+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Fold-time reap leaves a multi-repo ticket's worktrees in other repositories

## Question

Filed from [t42](../fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk.md)'s Resolution. Fold-time `reap` removes the `prog/<slug>/<id>` worktree of a closed ticket in the repository it runs in. A multi-repo ticket's worktrees in other repositories are left to the hourly `sweep.py`. Should `reap` also remove those, under the same gates for each repository the ticket lists in `repos`, or is the hourly sweep the right owner of them?

## Look at

- `crates/relais/src/programme/reap.rs`: how it resolves a ticket's worktree and repository.
- The `repos` field of a multi-repo ticket's front matter.
- [t42](../fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk.md)'s Resolution, the hourly sweep line.

## Answer looks like

A decision in the Resolution: either `reap` covers each repository in `repos` with a test that a merged multi-repo ticket's worktrees in two repositories both go, or the hourly sweep stays the owner and the Resolution says why.
