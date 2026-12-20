+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A drive-level test of the once-per-session dirty-held marker

## Question

Filed from [f209](f209-dirty-worktree-at-end-is-held.md)'s final answer (PR #1234). The drive appends `ticket_held` for a dirty worktree once per session, kept to one page by a `dirty-held` marker in `drive.rs`. The plan's Verification lists that marker as not covered: no test runs the drive pass twice on the same dirty ended worktree.

## Look at

- `crates/greenlift-programme/src/programme/drive.rs` (the `dirty-held` marker).
- `crates/greenlift-programme/src/programme/reap/lossless/tests.rs`, f209's tests.

## Answer looks like

A passing test: two drive passes over one ended session with a dirty worktree append exactly one `ticket_held` line to `events.jsonl`.
