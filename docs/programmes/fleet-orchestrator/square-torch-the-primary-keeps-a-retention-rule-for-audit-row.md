+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais-fabric"]
+++
# The primary keeps a retention rule for audit rows naming no ticket

## Question

dark-cliff's prune drops only audit behind folded tickets. Audit rows that
name no ticket (reads, node beats, day spend, seats, refusals) are never
pruned, so the primary's `audit` table still grows without bound. Choose and
build a retention rule for them that keeps what the kill switch, the spend
ceiling and a `resume` still read.

Filed by the fold of dark-cliff (its leftovers, 2026-12-27).

## Look at

- dark-cliff's Resolution ("Limits").
- relais-fabric `crates/primary/src/lib.rs`, `crates/primary/tests/prune.rs`.

## Answer looks like

A test on a real Postgres: ticketless audit older than the rule is removed,
the newest of each kind a reader needs survives, and `resume` and the spend
read answer as before.

## Resolution

gist: the primary's worker drops audit rows that name no ticket or event once they are 7 days old, keeping the newest of each (op, outcome); `resume`, spend and the control answer as before.

decided-by: agent (ADR-0080); reopen: set status = "open" in this file.

- **What goes.** An audit row more than 604,800 s older than the primary's clock: reads,
  beats, day spend, seats, intents, refusals, holders' sweeps.
- **What stays.** The newest row of each (`op`, `outcome`) pair, whatever its age, and
  the lease audit (`acquire`, `renew`, `release`, `resume`, `write_fleet_row`) of any
  resource that has a `ticket` or `event` lease. dark-cliff's prune drops only that of
  folded tickets, in programmes past 1 MB; event audit stays.
- **No reader loses an answer.** The kill switch and the ceiling (`fleet_control`), spend
  (`fleet_spend`, `task_spend`) and `resume` (`lease`) never read `audit`. The rule is in
  [shared-state](../../shared-state.md).
- **When.** The worker looks after it has answered and pinged, never inside a request, nor
  while its connection is dead or a drain has started: 5,000 rows by `id` per look, each
  statement bounded to 1 s, halving the slice after a timeout; a pass ends and restarts
  1 h later. Index `audit_kind` (`0012`) serves the newest-of-kind probe, applied under
  famed-cup's schema lock.
- **Proof.** relais-fabric `crates/primary/tests/expire.rs` (8 tests on a real Postgres):
  superseded ticketless rows past 7 days go, the newest of each kind and every ticket and
  event row stay, and `resume`, `fleet_control`, `fleet_day_spend`, `fleet_nodes`,
  `fleet_rows`, `holds` and a budgeted `reserve` answer as on a database never expired.
  `prune` (14) and `health` (29) pass.
- **Landed.** relais-fabric #33. Not yet live: the image reaches the cluster with the next
  fabric release and homelab pin.
- **Roll back** by reverting relais-fabric #33. Expired rows do not come back; no call
  reads them.

Plan: [2026-12-28-ticketless-audit-expires](../../plans/2026-12-28-ticketless-audit-expires.md).
