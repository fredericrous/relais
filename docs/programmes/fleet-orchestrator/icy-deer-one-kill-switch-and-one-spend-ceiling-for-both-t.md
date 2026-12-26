+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["svelte-flock-the-primary-holds-the-fleet-s-shared-rows"]
repos = ["relais"]
+++
# One kill switch and one spend ceiling for both ticks

## Question

`relais orchestrator stop` and `start` write the shared switch and the local
stop file, and a tick stops when either says stop. The ceiling and a day's
lift are one shared row. Each pass writes this node's day spend (never lower
than the figure already there), the sum over nodes is what trips, and a trip
writes the shared stop. The figure includes the sessions the tick launched into
actors: read their cost from each launch's result. A node's last figure stays
counted while it sleeps. This does not wait for the primary's per-dispatch
spend counter (broad-poppy), which stays the run-level cap's.

The shared switch's row type is `FleetStop` in
`crates/relais/src/shared_state/fleet.rs` (svelte-flock); lanky-bay's plan's
Behaviour section shows the older shape. Convert between `FleetStop` and the
orchestrator's `Stop` time in one place, not at each call.

## Look at

- lanky-bay's Resolution (point 5).
- `crates/greenlift-programme/src/programme/orchestrator.rs`, t28, t33, t34.

## Answer looks like

`cargo test -p relais --test fleet_ceiling` passes: two nodes each under the
ceiling and over it together trip both, and a stop on one node stops the other.
