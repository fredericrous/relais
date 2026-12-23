+++
type = "grilling"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "homelab"]
+++
# How a homelab tick and a laptop tick drive the fleet together, with no leader

## Question

The person, 2026-12-23: one `relais-tick-loop` on the homelab and one on the
laptop, working together in a decentralized way. The homelab tick is always
on; the laptop tick runs only while the laptop is open and adds the Mac's
seats. Neither is the leader. Decide:

1. **The shared state both ticks read and write:** claims, launch records,
   the ledger and spend. Candidates: relais-fabric's primary on the homelab
   (the closed shared-state layer, agents-many-nodes G5), Kubernetes Leases,
   or git refs on the remotes. What does a tick do when it cannot reach it
   (the laptop off-LAN, the primary down): stop launching, or launch on its
   own seats only?
2. **Claiming without a leader:** each tick claims a ready ticket with a
   fenced lease (a compare-and-set with a fencing token) before it starts it,
   and starts sessions only on its own host's seats: the homelab tick in
   cluster actors, the laptop tick on the Mac. t55's rule (cluster when a seat
   is free, else the Mac) becomes a per-tick rule: which tick takes a ready
   ticket first when both see it?
3. **The laptop closing:** a Mac session is suspended by sleep, not killed.
   When its lease lapses, may the homelab tick relaunch the ticket in an
   actor, and what fences the Mac session when the laptop wakes (its push,
   its claim refresh, its fold)?
4. **Who folds an event:** the per-event `claude -p` (t27) runs on the tick
   that holds the session's claim; when that tick is gone, which peer folds
   it, and how is a fold made once only?
5. **Kill switch and spend ceiling:** one switch and one ceiling for both
   ticks, read from the shared state.

Placement stays a deterministic rule; no model chooses a place (the
person accepted this on 2026-12-23).

## Look at

- t55's Resolution (which sessions start in the cluster), t56 and t58.
- The claim code: `relais programme claim`, the launch records
  (`crates/greenlift-programme/src/programme/launch/record.rs`).
- homelab-offload t44 and this map's broad-poppy (an actor's spend through the
  shared counter, `shared_state = "external"`), and `docs/shared-state.md`.
- homelab agents-many-nodes: an-t04 (what binds the coordinator to the
  laptop), an-t11 (lease fencing) and an-t07 (node identity).
- The memory note on the tick: launchd children cannot reach the LAN, so the
  laptop tick runs as `relais-tick-loop` in a herdr pane.

## Answer looks like

A Resolution answering 1 to 5, a decision record if it changes ADR-0092 or
ADR-0009, and the build tickets it implies filed in this map (at least the
shared claim store and the lease takeover), each with a command that proves
it.
