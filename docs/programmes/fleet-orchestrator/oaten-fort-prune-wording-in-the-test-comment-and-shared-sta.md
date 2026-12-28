+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: an intent on a pruned ticket's resource keeps its own audit but not the ticket's; a name over 1,000 bytes loses only its record.

- **The test comment** (relais-fabric `crates/primary/tests/prune.rs`) now says
  that the 1,000-byte bound is on the audit: a longer name loses only its record
  and keeps all its audit.
- **The contract** ([shared-state](../../shared-state.md), "A primary may drop a
  finished ticket's record") now says what an intent on the same resource does:
  its own rows (`claim_intent`, `release_intent`) stay, and the ticket's older
  audit still goes. It also names the 1,000-byte bound.
- **No code changed.** relais-fabric's `scripts/conformance.sh` passes on
  2026-12-28, the 14 prune tests included.

Plan: [2026-12-28-prune-wording-names-intents](../../plans/2026-12-28-prune-wording-names-intents.md).
