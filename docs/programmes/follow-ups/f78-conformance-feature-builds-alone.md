+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `conformance` now enables greenlift-core's `testing`, so `relais` builds with that feature alone, and `make lint` and CI's `lint` job check that build.

`conformance = ["greenlift-core/testing"]` in `crates/relais/Cargo.toml`.
The suite's only use of `testing` is `greenlift_core::test_support` (scratch
directories). `cargo check -p relais --no-default-features --features
conformance` failed with three errors before and exits 0 now, on the pinned
toolchain and on Rust 1.89, the declared floor. A throwaway crate outside
the workspace that depends on `relais` with only that feature compiles too.
The same command is a line of `make lint` and a step of CI's `lint` job,
without `--all-targets`: relais's own dev-dependencies enable `testing`,
which is why tests and clippy never saw the break.

The contract for a client changes from "`conformance` plus its own
dev-dependency on greenlift-core" to "`conformance` implies `testing`".
`testing` also builds greenlift-core's failpoints and PTY helpers, so a
client enables `conformance` from `[dev-dependencies]` only. A failpoint is
armed only by a test's explicit call.

The tag: v0.108.0 contains `2e2395a6f`, the rev the closed client pins and
ran its suite at, so the client can pin v0.108.0 now. v0.108.0 predates this
fix: the client keeps its dev-dependency on greenlift-core until it pins the
next tag after v0.108.0, which this ticket does not cut. Dropping that
dev-dependency, and checking that the client lists `conformance` under
`[dev-dependencies]` only, are the homelab agents-many-nodes programme's
steps.

Plan: `docs/plans/2026-12-11-conformance-feature-builds-alone.md`.
