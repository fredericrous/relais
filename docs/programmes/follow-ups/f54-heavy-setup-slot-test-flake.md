+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The setup-takes-one-slot test flakes on a jammed host

## Question

`verify::heavy::tests::setup_keeps_one_slot::a_setup_takes_one_host_slot_for_all_its_steps` failed once under load (2026-11-26, takes == 1 over a shared `waits.jsonl`) and once in the v0.93.0 pre-push gate (2026-11-27, `other.poll()` not Granted at `tests.rs:2340`); both passed on rerun. A load-dependent flake from #624.

## Look at

- `crates/relais/src/verify/heavy/tests.rs` around line 2340.
- f48, the sibling env flake in the same module.

## Answer looks like

A repro on a loaded host that goes red, then a fix that waits on the grant rather than racing it; or a Resolution that says why it cannot reproduce.
