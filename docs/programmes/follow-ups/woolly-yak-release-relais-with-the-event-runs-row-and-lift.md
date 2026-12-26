+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Release relais with the event-runs row and lift the orchestrator stop

## Question


Ticket alpine-bakery landed the `event runs: N of M running` row in `relais slots` (PR #1381). The orchestrator stop that waited on it is still on. Release relais with this change (the `tag-release` skill), install it, lift the stop (`relais orchestrator start`), and while a real event run is alive compare the `event runs` row with a hand count of the live `claude -p "You are a model run of the relais tick…"` processes.

## Look at

- `crates/relais/src/cli/event_runs.rs`, the row's source.
- `alpine-bakery-event-model-runs-count-against-the-host-session.md` and `timely-barn-the-host-session-cap-of-5-was-passed-10-ticket-s.md`, which hold the stop's reason.

## Answer looks like

A tagged release with the row, the stop lifted, and a note of the row against the hand count (equal, or the difference found and filed).

## Done when

- The release is published and installed on this host.
- `relais orchestrator start` has run and the stop is off.
- The row and the hand count agree, or the gap is filed as a ticket.
