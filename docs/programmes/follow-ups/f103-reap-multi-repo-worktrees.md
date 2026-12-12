+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the hourly sweep stays the owner of a multi-repo ticket's worktrees in other repositories; `reap` keeps to the map's repository.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f103-reap-multi-repo-worktrees.md

- `reap` takes one `repo_dir` (`Request`, `crates/relais/src/programme/reap.rs`) and lists that repository's worktrees for `refs/heads/prog/<slug>/<id>`. `load.rs` already resolves a `repos` name to a checkout under the programme root, but only as a yes/no check, so a resolver would not be a guess. `reap` still keeps to its own repository: the other owner exists and the cost of leaving it is bounded (below).
- `sweep.py` already audits every repository under `~/Developer` and every worktree wherever it lives. It applies the same gates to each (clean tree, HEAD on origin or squash-merged, no process inside, no live claim) and a 30 minute idle guard (`MIN_IDLE_MINUTES`, confirmed in f102; a fresher branch goes on to the PR gates). A closed ticket's `prog/*` worktree in another repository is removed at its next hourly run, so the only cost of leaving it there is up to about 90 minutes of disk (one idle window plus one hourly run).
- A second owner would duplicate the gates in two places and let them drift, which is the situation t42 chose to avoid by sharing `removed.jsonl` and `removing.jsonl` between the two.
- No code change. A test for "worktrees in two repositories both go" would pin a behaviour `reap` does not have. Reopen if the 90-minute delay shows up as a disk-floor stop (`disk_floor`) caused by other repositories' worktrees.
