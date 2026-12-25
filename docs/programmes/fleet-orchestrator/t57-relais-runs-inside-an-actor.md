+++
type = "task"
mode = "hitl"
status = "open"
lane = "factory"
blocked_by = ["t55-which-sessions-start-in-the-cluster"]
repos = ["relais", "homelab"]
+++
# A ticket session in an actor can start relais runs

## Question

This was t12 (dropped, not reused), also agents-many-nodes an-t33. an-t42
found that no relais run works in an actor: relais keys its trust grant on
`origin`'s URL, the image's seed repository had no `origin`, so the grant
an-t48 recorded is lost once the session adds it. The session is told to do
the work itself, which skips the plan panel's relais runs and the routing rule
every session follows. Granting with `origin` set needs an image rebuild and,
per an-t42, the person's yes: that is why this ticket is hitl.

What grant does an actor's session need, recorded how (baked at build with
`origin` set, or written at start from a key the egress gateway injects), and
what may it spend? relais's ledger caps spend per node (homelab-offload t03);
homelab-offload t24 found the proxy itself does not record spend per run.

## Look at

- homelab an-t42's Resolution ("No relais run in the actor"), an-t48 (the
  harness image) and `scripts/substrate/relais-actor/Dockerfile`.
- relais trust: where a grant's key is computed from the remote URL.
- homelab-offload t03 and t24 (the proxy key, spend in the ledger).

## Answer looks like

The grant's shape and where it is written, the person's yes recorded with its
date, a rebuilt image digest, and one actor session whose `relais run` starts
and settles, with its ledger row.

## Handoff

held: needs the person's recorded yes (with its date) on the actor-image relais grant: rebuild the image with `origin` set, or write the grant at start from a key the egress gateway injects, and its spend cap. No session can give that yes (an-t42). The 2026-12-17 session stopped before any branch, rebuild or cluster run. Once the person answers, relaunch the ticket.
