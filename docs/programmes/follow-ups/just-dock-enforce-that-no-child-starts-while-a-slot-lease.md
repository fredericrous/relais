+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Enforce that no child starts while a slot lease is taken

## Question

The fix for the seats-test panic (lyric-shore, PR #1427) holds only by convention: no child starts while a lease is taken if every later test in `crates/relais/tests/programme_capacity.rs` spawns its children through the `start` or `output` helpers. Nothing enforces that. Should a check fail when a test in that file spawns a process directly (`Command::spawn`, `.status()`, `.output()` outside the helpers)?

## Look at
- `crates/relais/tests/programme_capacity.rs:32` (`CHILD_STARTS` lock), `:37` (`start`), `:47` (`output`), `:190` (`lease_in`).
- `slots_are_granted_in_a_row_while_children_start` in the same file: the test that is red without the guard.

## Answer looks like
- A check, run by the test suite or `scripts/` gate, that fails on a direct child spawn in `programme_capacity.rs` outside `start`/`output`, shown red on a forced direct spawn and green on the current file.
- Or a written decision that the convention stays, with the reason.
