+++
type = "task"
mode = "afk"
status = "open"
repos = ["relais-fabric", "homelab"]
blocked_by = ["grim-cork-release-relais-fabric-with-the-batched-prune-and"]
+++
# Measure the prune's first read after a primary restart on the homelab

## Question

On the homelab, after the batched prune is released and pinned (grim-cork),
time the prune's first read after a `relais-primary` restart, when the cache
is cold, against the 1 s statement limit. Locally the cold read's 1 MB size
check took 918 ms under EXPLAIN (ample-crate), close to the limit. Does the
first read on the homelab stay under 1 s?

## Look at

- ample-crate's Resolution, "Limits" and the cold-table note.
- The primary's log for the `57014` line and the prune's log line
  (`a full audit batch, its records kept for a later read past 1 MB`).

## Answer looks like

A recorded time for the first read after a restart on the homelab, with the
restart's time and the primary log line, and a verdict: under 1 s, or a
`57014` that says lower `BATCH_TICKETS` or `BATCH_AUDIT` in `prune.rs` and
release relais-fabric.

## Resolution

