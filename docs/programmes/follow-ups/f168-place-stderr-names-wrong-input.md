+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The placement stderr line names the wrong input when the load is NaN or negative

## Question

Filed from t40's final answer (PR #1003). When the 5-minute load average or the CPU count cannot be used (NaN, or a negative load), the one stderr line says the load or CPU count could not be read, but the value named may be the wrong input. Rated low and left as is.

Should the message name the input that was actually rejected? The parser already rejects a NaN or negative load (`sample_5m` in `crates/greenlift-core/src/procs.rs:38`); the wrong name shows only when a non-finite load or `ncpu == 0` reaches the caller directly (`crates/relais/src/runner/placement.rs:20-24`).

## Look at

- `crates/relais/src/runner/placement.rs` lines 20 to 24, and the stderr message it prints.
- `greenlift_core::procs::sample_5m` at `crates/greenlift-core/src/procs.rs:38`.

## Answer looks like

A message that names the rejected input, with a test for a non-finite load and for `ncpu == 0`. The Resolution says which input it names.

## Resolution

gist: the placement stderr line names the load average when the load is missing, NaN, infinite or negative, and the cpu count otherwise (`ncpu` missing or 0); with both bad it names the load average. The wording "unreadable" is kept.

`rejected_input` and `unreadable_notice` in `crates/relais/src/runner/placement.rs`; a test checks the name against what `Placement::decide` rejects. Plan: `docs/plans/2026-12-15-placement-stderr-names-rejected-input.md`.
