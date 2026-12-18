+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "homelab"]
+++
# Usage rows leave an actor before it is deleted

## Question

An actor's relais ledger is lost when the actor is deleted unless pushed out first (an-t05). Decide: push its rows to the laptop's view before deletion, or accept per-node ledgers and sum them for the Destination's spend cap (t03: capped per ledger).

## Look at

- t02's Resolution (`t02-remote-launcher.md`), follow-up 2.
- t03's Resolution (spend per ledger, so per node).

## Answer looks like

One path, with a test or a measured actor run showing the rows reach the laptop, and the spend cap read across nodes.

## Resolution

gist: an actor's spend reaches the laptop through the shared counter, not by pushing ledger rows; per-node ledgers stay and the daily cap reads the counter.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t44-actor-usage-out-of-actor.md

Decided 2026-12-18 in a drive, from the code on main.

- **Path:** keep per-node ledgers (an-t01) and read the cap across nodes from
  the shared counter. With `shared_state = "external"` every settle an actor
  makes (the coordinator's, or a run's own through
  `node::book_unmanaged_spend`) lands on the primary at once, so nothing is
  lost when the actor is deleted, and `node::daily_spent` reads that counter
  on the laptop and on the actor alike (`docs/shared-state.md`).
- **Why not push rows:** nothing in relais publishes rows (`publish` has no
  caller), and a row's `run_id` names a run the laptop's ledger does not
  hold, so an import would need a new schema and a node column for a figure
  the counter already carries.
- **Evidence:** `two_nodes_with_their_own_ledgers_share_one_day_for_the_cap`
  (`crates/relais/src/shared_state/node.rs`): two nodes settle 300 and 450
  into one primary, each with a row in its own ledger, the actor's ledger
  file is deleted, and the laptop's `daily_spent` reads 750; its ledger alone
  reads 300. It is a test against the
  seam's fake primary, not a measured actor run.
- **Residual loss:** settles the primary refused or that waited past a day
  (`docs/shared-state.md`) live only in the actor's ledger; the 5%
  counter-versus-ledger check is the trigger to revisit.
- **What is lost:** the actor's per-run rows (phases, models, outcomes) die
  with it; only the spend survives. A report by run across nodes is not
  built. The launcher's readback may carry `relais report runs --json` (a
  read-only command) before deletion if the person wants run lines.

Follow-ups for the fold:

1. A conforming primary must exist in the actor image (`shared_state =
   "external"` needs the closed client, an-t13): the actor image's machine
   settings are an agents-many-nodes matter, unproven here.
2. The orchestrator's daily ceiling (`relais orchestrator`) counts only the
   drive's own sessions from transcripts on this machine, so a ticket session
   running in an actor is not in it; it needs the counter or a launcher
   readback of the session's cost.
