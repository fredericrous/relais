+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Fold worktrees the pass still leaves to the hourly sweep

## Question

Filed from [f207](f207-drive-removes-ended-worktrees.md)'s final answer (PR #1225). The pass removes `prog/<slug>/<id>-fold` worktrees, but `docs/fold-*` branches carry no programme slug and a squash-merged fold is not on base by sha, so both stay for the hourly sweep. Should the candidate list widen to `docs/fold-*`, and should a squash-merged fold (its PR merged, remote branch pruned) count as safe?

## Look at

- `crates/relais/src/cli/programme/reap/lossless` and `drive.rs` (`remove_lossless`).
- f207's Resolution.

## Answer looks like

A merged change that removes both kinds under the f206 gates, with a test each; or a Resolution saying why the hourly sweep keeps them.
