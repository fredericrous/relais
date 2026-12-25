+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the primary holds the fleet's shared rows; relais v0.124.0 defines them, and the deployed primary runs the build that serves them.

decided-by: agent (ADR-0080); reopen: set `status = "open"` in this file.

- **relais** (#1411, released in v0.124.0 by #1414). `SharedState` gains ten
  required calls: the ticket's row, `resume`, an event with no ticket, the node
  heartbeat, the day's spend, and the one switch and ceiling. `LocalState`
  answers `NodeDecides`, so one node behaves as before. The types are in
  `crates/relais/src/shared_state/fleet.rs`; the rules in `docs/shared-state.md`.
- **The row hangs on the ticket's existing lease**, so two leases can never
  disagree about who holds it. `resume` compares `tenure_epoch`, the epoch at
  which the present holder's tenure began.
- **State transitions stay out of the primary**: the tick that holds the lease
  decides them, so changing a rule needs no rollout.
- **relais-fabric** (#19, tag `v0.124.0+fabric.1`). Migration `0005_fleet.sql`,
  the wire calls and the client. `scripts/conformance.sh`, which runs relais's
  own suite against the primary on a real Postgres, passes.
- **Rollout** (homelab #2535, 2026-12-25). Both containers run
  `sha256:aa4c8a2b839b…`, built from that merge, Ready with 0 restarts after ten
  minutes; the new tables exist and the leases held before it are kept. No authenticated
  call was made: the operator door is homelab an-t151.

Left to later tickets, both before any node switches to `external`:

- **One key per ticket.** `claim::repo_key` hashes the local checkout path, so
  two hosts give one ticket two keys and both could start it. homey-quill must
  pass a key equal on every node (`docs/shared-state.md`, `repo_key`), with a
  test where two checkout paths give one key.
- **The homelab tick's identity.** The heartbeat, the day's spend and the
  switch are operator-only calls. an-t152 grants only task principals, so no
  ticket yet gives the homelab tick an identity they accept.

Plan: `docs/plans/2026-12-24-primary-holds-fleet-rows.md`.
