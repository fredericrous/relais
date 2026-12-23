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
