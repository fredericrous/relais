+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["lanky-bay-two-ticks-share-one-fleet"]
repos = ["relais", "relais-fabric", "homelab"]
+++
# The primary holds the fleet's shared rows

## Question

Build the shared rows lanky-bay decided. Public relais: `SharedState` gains a
per-ticket fleet row (holder, epoch, expiry, node, session, launched by the
tick or by hand, state `running | reported | folding | folded | held`, the
report line, attempts, the UTC day a cluster launch failed), a heartbeat per
node, a day-spend figure per node, and the one kill switch and ceiling; a
`resume(resource, holder, epoch)` that grants a lapsed lease only while nobody
else has held it since; and the same for an event with no ticket (a drained
map, a red main). `LocalState` answers "the node decides", so one node behaves
as today. relais-fabric: the tables, the wire calls, the client, the
conformance run; then the rollout of `relais-primary`.

## Look at

- lanky-bay's Resolution, `docs/shared-state.md`, `crates/relais/src/shared_state/`.
- relais-fabric `crates/wire/src/lib.rs` and `crates/primary/src/lib.rs`
  (`Kind::Ticket` is already 30 minutes; `Acquire` grants any lapsed row).

## Answer looks like

`cargo test -p relais --features conformance fleet_rows` passes in relais (the
cases run on `FakeState`), the same conformance run passes against the primary
in relais-fabric, and the deployed primary is the version that serves the calls.

## Handoff

2026-12-24 held: relais run `run-663576c9b051c-a91c` ended `budget_exhausted`.

- **Why.** Its wall clock ran out while a check was queued for a host slot
  (position 16). Its candidate, tree `d32d33004681`, is commit `25c97c20b` on
  this branch, byte for byte. relais did not accept it.
- **What its checks said.** fmt, module-cycles and the child-cycles gates it
  reached passed. clippy and the full `cargo-test` gate have no verdict:
  `cargo-test` was cut off after 4091 passing tests and no failure.
- **relais-fabric.** Phase 3's code is on the branch of the same name there.
  Its last commit pins the client to a commit of this branch, not to a release.
- **Not done.** No pull request, merge, release or rollout. The deployed
  primary does not serve these calls.
- **Next.** Settle the candidate with a relais `verify` run naming
  `{"run": "run-663576c9b051c-a91c"}` when the host is quiet; it runs no
  worker. Once accepted: rebase, land phase 1, then the plan's phases 2 to 5.
  In phase 3, move the client's pins to the v0.120.0 tag and add `RELAIS_VERSION`,
  `FABRIC_N` and `locks/v0.120.0.Cargo.lock`.
- **Also open.** The mutation check (drop the `tenure_epoch` test from
  `resume`; the resume check must go red) has not been run.
