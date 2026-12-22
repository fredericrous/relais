+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# An unreadable actor result warns on every tick

## Question

Filed from t49 (#1215). The orchestrator's ceiling reads an actor session's
cost from `launches/<session>.json`. When that result is unreadable, the
session is estimated like any launch and one stderr line is printed, but the
line repeats on every tick until the record leaves the 2-day window.

Should the warning print once per session (for example, remembered in the
tick's state), so a persistently unreadable result does not fill the log?

## Look at

- `crates/relais/src/cli/orchestrator/actor.rs` (the readback and its stderr
  line).
- `launch::result_cost_micros`.

## Answer looks like

One test: two ticks over the same unreadable result print the line once.
