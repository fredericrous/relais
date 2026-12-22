+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# file inbox lines as tickets

## Question

Add `relais programme file-inbox`: read `<git-common-dir>/greenharness/inbox.md`, file each line through `new-ticket` in a worktree from origin/main, commit, open one PR, and remove a line only after its commit exists. Exit 23 from the forge keeps the line.

Asked by the session that queued 147 inbox lines across 15 repositories while the allocator was not released.

## Look at

`crates/relais/src/cli/programme/new_ticket.rs`; worktree-task Handoff inbox filing

## Answer looks like

A merged `file-inbox` verb with tests; one PR per repository filing its inbox
