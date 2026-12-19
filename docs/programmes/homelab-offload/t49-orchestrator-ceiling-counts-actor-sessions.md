+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The orchestrator's daily ceiling counts sessions run in an actor

## Question

`relais orchestrator`'s daily ceiling counts only the drive's own sessions from transcripts on this machine, so a ticket session running in an actor is not in it. Decide: read the shared counter, or have the launcher's readback carry the session's cost.

## Look at

- t44's Resolution (`t44-actor-usage-out-of-actor.md`), follow-up 2.
- fleet-orchestrator t23 and follow-ups f51 (the ceiling and its sources).

## Answer looks like

One source for an actor session's cost in the ceiling, with a test where a session run in an actor trips the stop.
