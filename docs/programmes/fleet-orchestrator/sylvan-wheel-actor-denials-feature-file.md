+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `features/read-actor-denials.md` maps `actor_denials.rs` (one SAN's gateway-log refusals verified, failed lookups suspected, coverage Incomplete or Unknown, no consumer yet), and `greencrag check` exits 0.

The feature has two Scenarios, `gateway-log-read` and `gateway-log-unread`. Its Rules state what counts as verified and as suspected, that coverage is never complete, and the three Unknown conditions: the log was not read, the gateway pod is newer than the run's start, or the actor's output shows an allowed call yet the log holds no line of it in the run window. They also state two limits of the parser: a record of an unrecognised shape is not counted, and a codec error's target is inferred. The Notes say nothing calls it until the coordinator reads the gateway log (good-moon grants that read).

The mapping check is `greencrag check`. It already failed on main, because `crates/relais/src/cli/outcome.rs` was in two features; `features/watch-host-slots.md` now names only its `Sighup` symbol. Three `after-malformed` warnings remain in `features/work-programme-tickets.md` and do not fail the check.

decided-by: agent (ADR-0080): a feature of its own, not a Rule of another; reopen: set status = "open" in docs/programmes/fleet-orchestrator/sylvan-wheel-actor-denials-feature-file.md
