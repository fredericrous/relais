+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Split the retired-aval-key error into two variants

## Question

t22 review, lang:rust (2026-11-27): split `PolicyError::RetiredAvalIntegrationKey { greentopo_also_set }` into two unit variants and drop the `then().flatten()` in `probe_integrations_in`. Once an-t35, f73 and f33 land, rename the internal `AvalCli`, `AvalVerdict`, `aval_resolve*` and `run_aval` to greentopo names.

## Look at

- `crates/greenlift-policy/src/policy/mod.rs`: `PolicyError`.
- `crates/greenlift-policy/src/tooling.rs`: `probe_integrations_in`.

## Answer looks like

The two variants with their messages unchanged, and the renames in one commit, with `cargo test` green.
