+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The `conformance` feature builds on its own

## Question

Found by homelab agents-many-nodes an-t137 (the closed `relais-primary`
client in `relais-fabric`): at relais `2e2395a`, depending on `relais`
with `features = ["conformance"]` does not compile, because
`shared_state::conformance` needs greenlift-core's `testing` feature,
which the `conformance` feature does not turn on. The closed client works
around it with a dev-dependency on greenlift-core. Make `conformance =
[...]` in `crates/relais/Cargo.toml` enable what the suite needs, and add a
check that builds the crate with only that feature, so an external
client's build is pinned.

Also owed by the same programme: a relais release tag after v0.107.0 that
carries the an-t23 and an-t27 conformance cases, so the closed client can
pin a tag instead of a `rev`.

## Look at

- `crates/relais/Cargo.toml` `[features]` and the `shared_state::conformance`
  module's imports.
- greenlift-core's `testing` feature.

## Answer looks like

A merged change and a CI or pre-push step running
`cargo check -p relais --no-default-features --features conformance` (or
the equivalent) green, released in the next tag.
