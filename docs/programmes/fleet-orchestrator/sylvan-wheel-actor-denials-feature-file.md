+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A feature file for the actor denial source

Moved from homelab-offload t66 on 2026-12-23, when that programme wound down. In this ticket a bare `tNN` other than its own id means a homelab-offload ticket (`../homelab-offload/`), not one of this map's.

## Question

t62's code review flagged `actor_denials.rs` as unmapped to any feature
under `features/`. Add the feature file that maps it: what the actor denial
source reads (the gateway log for one actor's SAN), what it counts as
verified and suspected, and its Unknown conditions. Note that it has no
consumer until the coordinator reads the gateway log (t63).

## Look at

- `features/` for the format and how a module is mapped to a feature.
- t62's Resolution and t51's "Coverage rule".

## Answer looks like

A feature file under `features/` that maps `actor_denials.rs`, and the
repository's feature-mapping check passes.
