+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Check that a push adding lines to an over-limit file still fails

## Question

Filed from f88's Resolution (closed 2026-12-12, PR #868). f88 says a push that adds lines to an over-limit file still fails, through the 33-file ratchet and the `size --staged` growth check, and that the file ratchet and growth check were left untouched. f88's session did not run that case directly. Does a staged change that adds lines to an over-limit file, such as `crates/relais/src/prune.rs` (1498 lines on origin/main, waived by f88), fail the gate?

## Look at

- the `greenspotter-size-tree` and staged-size gate definitions in the greengate config, and what they read
- ADR-0089 (`code.size-signals`) and f88's Resolution

## Answer looks like

A Resolution that records the gate output for a throwaway staged change adding lines to one over-limit file, showing the failure, with the change not pushed. If it passes, a Resolution that names the gap and the fix in the repository that owns the gate.
