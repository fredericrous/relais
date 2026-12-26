+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# remove_lossless is 101 lines

## Question

Filed from [f207](f207-drive-removes-ended-worktrees.md)'s final answer (PR #1225). `remove_lossless` grew to 101 lines, one over the size check's limit of 100 (the check warns, it does not block). It is 102 lines on 2026-12-25 (seen by t68, PR #1415), now in `crates/relais/src/cli/programme/drive/steps.rs`. Split it so it is within the limit, behaviour unchanged.

## Look at

- `crates/relais/src/cli/programme/reap/lossless` and `drive.rs` (`remove_lossless`).
- f207's Resolution.

## Answer looks like

A merged refactor with `remove_lossless` at or under 100 lines and the existing tests unchanged.
