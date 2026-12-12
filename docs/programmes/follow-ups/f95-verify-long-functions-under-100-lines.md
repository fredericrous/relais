+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Two verify functions moved whole are over the 100-line limit

## Question

Filed from t22's Resolution (`relais-modularise`, 2026-12-10, PR #791). The split moved two functions whole, so the commit gate's `greenspotter-size` flags them, and each carries a `holds-until: 2027-03-01` waiver: `run_attempt` in `crates/greenlift-verify/src/verify/run.rs` (219 lines, limit 100) and `acceptance_gaps` in `crates/greenlift-verify/src/verify/settle.rs` (117 lines). Each waiver holds while the function stays one pass, and ends when it gains a branch or an evidence kind. Should each be cut below 100 lines now, with the behaviour unchanged?

## Look at

- `crates/greenlift-verify/src/verify/run.rs` around `run_attempt` (the waiver comment is at line 183).
- `crates/greenlift-verify/src/verify/settle.rs` around `acceptance_gaps` (the waiver comment is at line 17).
- ADR-0089 (`code.size-signals`), through `greentopo resolve`, for what the 100-line signal is.

## Answer looks like

Both functions are below 100 lines, with their helpers split out and private to the child module, the `holds-until` waivers removed, and the crate's test count unchanged before and after; or a Resolution that says why each stays whole and what the waiver's end-condition now is.

## Resolution

gist: `run_attempt` 219 → 96 lines and `acceptance_gaps` 117 → 41, split into private helpers in the same files; both `holds-until` waivers removed, behaviour unchanged.

- `run.rs`: `admit_check`, `clear_stale_junit`, `check_command_and_log`, `spawn_and_wait` (with `wait_with_lease`, `emit_ended`, a `Watch` struct), `record_growth`, `exit_status`, `read_declared_junit`. `settle.rs`: `check_gap`, `holdout_gap`, `gate_gap`, `test_gap`.
- `cargo test -p greenlift-verify`: 235 passed before, 236 after (one test added for `check_gap`), 1 passed in the other target; clippy clean.
- Plan: `docs/plans/2026-12-12-verify-long-functions-under-100-lines.md`.
