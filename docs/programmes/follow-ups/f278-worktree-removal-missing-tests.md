+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Tests missing for the drive's worktree removal

## Question

Filed from [f207](f207-drive-removes-ended-worktrees.md)'s final answer (PR #1225). Three paths of the f207 change have no test: a fold merged to base with its remote branch pruned (`on_base`), the `worktree_removed` line the drive pass appends to `events.jsonl`, and a `Pending` event run counting as busy (`event_run_busy`). The author also did not rerun the tests after the rebase (CI did).

## Look at

- `crates/relais/src/cli/programme/reap/lossless` and `drive.rs` (`remove_lossless`).
- f207's Resolution.

## Answer looks like

Three passing tests, one per path.
