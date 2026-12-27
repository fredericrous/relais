+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric"]
+++
# The primary's containers take one lock around the migrations

## Question

Both relais-primary containers apply the schema at the same moment. In the
fabric.4 rollout `primary-operator` exited once with `schema: db error`, then
recovered (reported by an-t152); it did not recur in dark-cliff's rollout.
One lock (a Postgres advisory lock) around all the migrations would close it.

Filed by the fold of dark-cliff (its leftovers, 2026-12-27).

## Look at

- relais-fabric `crates/primary` migrations and their start-up path.

## Answer looks like

A test starting two primaries on one empty Postgres at once: both come up,
the schema is applied once, and neither exits.
