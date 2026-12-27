+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric", "relais"]
+++
# Prune wording in the test comment and shared-state doc

## Question

Two wording fixes left by dark-cliff's review: a comment in relais-fabric
`crates/primary/tests/prune.rs` says "names" where only the audit is meant,
and relais `docs/shared-state.md` (what a primary may drop) does not mention
intents.

Filed by the fold of dark-cliff (its leftovers, 2026-12-27).

## Look at

- relais-fabric `crates/primary/tests/prune.rs`; relais `docs/shared-state.md`.

## Answer looks like

Both texts say what the prune keeps and drops, intents included, and the
conformance suite still passes.
