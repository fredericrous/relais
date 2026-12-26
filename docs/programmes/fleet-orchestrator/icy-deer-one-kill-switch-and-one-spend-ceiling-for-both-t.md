+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: one row on the primary holds the stop, the standing ceiling and the day's lift; `stop.json` mirrors it, and the sum of the nodes' day spends trips it.

- `crates/greenlift/src/shared_state/switch.rs` (`FleetSwitch`) is the one place
  that reads and swaps the row and converts `FleetStop` and `Stop`. `orchestrator
  stop` and `start`, the tick's budget step and every start gate (`watch`, `drive`,
  `launch`, `relaunch`) go through it.
- `cargo test -p greenlift --test fleet_ceiling` passes (the crate was `relais` when
  this ticket was written): two nodes under the ceiling and over it together both
  stop, and a stop on one stops the other.
- A peer's `start` lifts the shared stop on every node; a node stopped alone
  stays stopped until its own `start`. decided-by: agent (ADR-0080)
- `start --ceiling-micros <n> --every-day` sets the standing ceiling. The first
  billed tick that states a budget fills an empty one. decided-by: agent (ADR-0080)
- A gate that gets no answer in 3 s starts nothing. What else a tick skips then is
  homey-quill's and steep-quail's.
- On `shared_state = "local"` the output is that of 0.125.0.
- Plan: `docs/plans/2026-12-26-one-switch-and-ceiling.md`.
