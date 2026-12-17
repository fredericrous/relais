+++
type = "task"
mode = "afk"
status = "open"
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
