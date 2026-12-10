+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `PolicyError::RetiredAvalIntegrationKey { greentopo_also_set }` is now two unit variants, `RetiredAvalIntegrationKey` and `RetiredAvalKeyBesideGreentopo`, with their messages unchanged; the `then().flatten()` removal rides f55, and the internal renames were already done.

2026-12-10. `retired_topo_key` returns the error to raise
(`Option<PolicyError>`), and the test compares both cases by value and
both messages word for word. Plan:
[2026-12-10-split-retired-aval-key-error](../../plans/2026-12-10-split-retired-aval-key-error.md).

- The `then().flatten()` in `probe_integrations_in`
  (`crates/greenlift-policy/src/tooling.rs`) is left to f55, the Doctor
  dangling-bin wording ticket: its branch
  `prog/follow-ups/f55-doctor-dangling-bin-wording` already replaces that
  expression with `match found_in_any_form(..)`. If f55 is dropped, that
  half of this ticket is undone.
- The renames of `AvalCli`, `AvalVerdict`, `aval_resolve*` and `run_aval`
  had already landed on `origin/main`: none of those names is left under
  `crates/`.
