+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# ticket id tests still missing

## Question

Phase 1 tests of the ticket-id allocator plan that were not written: a ref-only push from a session worktree through the real greengate pre-push hook; an expired reservation not reused (a seed forcing the same draw, refused and redrawn); an id reserved by an unmerged branch not handed out again. Also the review's request to stop treating "failed to update ref" and "cannot lock ref" as a taken id was kept on purpose by the plan: record why in a test that pins it.

## Look at

`crates/relais/tests/it/programme_ids.rs`

## Answer looks like

The three tests added and passing; the kept redraw behaviour pinned by a test.
