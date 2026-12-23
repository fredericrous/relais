+++
type = "grilling"
mode = "afk"
status = "closed"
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

## Resolution

gist: both ticks share one store, relais-fabric's primary; each claims a fenced 30-minute lease before it starts a ticket on its own seats, a lapsed lease is taken over and the old session fenced, one lease folds each event once, one switch and one ceiling cover both, and a tick that cannot reach the primary starts and folds nothing (ADR-0122).

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/lanky-bay-two-ticks-share-one-fleet.md

Facts it stands on (read 2026-12-23): claim files, `events.json`, the drive
lock, the stop file and the ceiling are local to one host; `relais-primary`
runs on the homelab (an-t46) and serves ticket leases with an epoch and a
30-minute TTL (relais-fabric `crates/wire`), but no spend counter
(`daily_spent` is `None`), no launch records and no switch; the Mac's operator
door (an-t151) and agent grants (an-t152) are open.

1. **Shared state: the primary.** Shared: claims, per-ticket launch and fold
   state, node heartbeats, day spend per node, the switch and the ceiling.
   Per node: the ledger (an-t01), launch files, transcripts, worktrees. Not
   Kubernetes Leases (a second claim store, no spend, a kubeconfig on the
   laptop), not git refs (no clock or expiry, two forges). **Unreachable: the
   tick starts, resumes and folds nothing**; running sessions go on. "Own
   seats only" was rejected: it starts a ticket twice exactly when the two
   hosts cannot see each other. Cost: a homelab outage also stops the
   laptop's starts. A node without `external` behaves as today, alone.
2. **Claiming.** Compare-and-set on the primary before the launch; each tick
   starts only on its own seats. The homelab tick takes a cluster-eligible
   ticket (t55) when it has a free seat. The laptop tick takes what needs the
   Mac, and an eligible ticket only past the peer's free seats or when the
   peer's heartbeat is older than 180 s. Each rule reads only shared facts and
   works with the other tick absent.
3. **The laptop closing.** Yes: 30 minutes after the last renewal the homelab
   tick relaunches a ticket it can run, from the pushed `prog/` branch.
   Unpushed Mac work stays in its worktree and is done again. A ticket only
   the Mac can run waits, and the woken session resumes if nobody took it. The
   fence: renew before tools and before the pass, kill or deny on
   `lease_lost`, refuse the old epoch's writes, never force-push. Not covered:
   a push or merge already running when the lid closed.
4. **Folding.** The launching tick; a peer after 180 s of silence or 10
   minutes unfolded. Once: a lease on the event plus a fold branch named from
   the session, checked for a merged PR before the run and before the merge.
5. **Switch and ceiling.** One each on the primary; either the shared or the
   local stop stops a tick; the ceiling is checked against the sum of both
   nodes' measured day spend.

Decision record: ADR-0122 restates `work.programme-map` (it held one tick, on
the laptop). ADR-0009 is not touched. Placement stays a rule; no model chooses.

Build tickets, filed with this one:
[svelte-flock](svelte-flock-the-primary-holds-the-fleet-s-shared-rows.md) (the
shared claim store),
[homey-quill](homey-quill-each-tick-claims-a-ticket-on-the-primary-before.md)
(claim before start),
[jade-grouse](jade-grouse-a-lapsed-lease-is-taken-over-and-the-old-session.md)
(the lease takeover),
[steep-quail](steep-quail-an-ended-session-is-folded-once-by-either-tick.md) (one fold) and
[icy-deer](icy-deer-one-kill-switch-and-one-spend-ceiling-for-both-t.md) (switch and ceiling).
zigzag-horse needs all five: its `blocked_by` is the fold's to extend.
