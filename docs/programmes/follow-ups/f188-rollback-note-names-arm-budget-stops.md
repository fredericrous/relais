+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The typed rollback note names the arm's budget stops

## Question

Filed from blue-factory t33's Resolution (2026-12-15, PR #1073), a gap
carried, not built. Since #1073 the typed rollback counts a budget stop the
arm caused (the attempt ceiling, or the work budget with under a minute of
host suspend) as not accepted, with its spend. The rollback note
(`Rollback::note`) does not say how many of the counted runs were such
stops, so a reader cannot tell a recipe that fails its checks from one that
runs out of budget. Add that count to the note.

## Look at

- PR #1073 and plan `docs/plans/2026-12-15-rollback-counts-arm-budget-stops.md`;
- `crates/relais/src/learn/typed_rollback.rs` (`Rollback::note`,
  `due_rollbacks`) and `learn/cycle.rs` (`rollback_ended`).

## Answer looks like

A rollback note that names the number of arm budget stops among the counted
runs, with a test; no change to which runs count or to the verdict.

## Handoff

held: PR #1141 (branch `prog/follow-ups/f188-rollback-note-names-arm-budget-stops`,
head `9e69679`) is rebased on `origin/main` and pushed; its checks are green
except `test (windows-latest)`, which fails in `greenlift-programme` `reclaim.rs`
on `origin/main` too. Merge (R&D push-gate on the head) and close remain. The
tick's event run (2026-12-17) could not relaunch it: `claim` exits 8 "driven by
the tick" (f210). Pause `follow-ups` in map.md to drive it by hand, or merge
#1141 yourself.
