+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A drive-level test of the once-per-session `dirty-held` marker

## Question

Filed from [f209](f209-dirty-worktree-at-end-is-held.md)'s final answer (PR #1234). The drive appends `ticket_held` to `events.jsonl` once per session for a dirty-worktree hold, through a `dirty-held` marker. The plan's Verification lists that marker as not covered by a test.

## Look at

- `crates/relais/src/cli/programme/drive.rs`, the `dirty-held` marker.
- f209's Resolution.

## Answer looks like

A passing drive-level test: two passes over the same held session append one `ticket_held` line.
