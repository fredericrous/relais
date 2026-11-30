+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# doctor names a dangling integration binary as not on PATH

## Question

t22 review (2026-11-27): `relais doctor` reports a dangling greentopo, or a dangling declared bin, as "not on PATH; install", while the run probe says "found at <path> but not runnable". Should doctor use the same `resolve_in` / `exists_in_any_form` check, so both say the same thing?

## Look at

- `crates/relais/src/doctor/mod.rs` around the integration probe (`default_bin`).
- `crates/greenlift-policy/src/tooling.rs`: `probe_integrations_in`, `exists_in_any_form`.

## Answer looks like

doctor prints the run probe's wording for a dangling binary, with a test that plants a dangling symlink.
