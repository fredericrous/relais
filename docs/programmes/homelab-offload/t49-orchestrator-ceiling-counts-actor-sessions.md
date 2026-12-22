+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the ceiling reads an actor session's cost from the launcher's readback (`total_cost_usd` of `launches/<session>.json`), not the shared counter.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t49-orchestrator-ceiling-counts-actor-sessions.md

Decided 2026-12-19 in a drive; plan `docs/plans/2026-12-19-orchestrator-ceiling-counts-actor-sessions.md`.

- **Why not the counter:** it carries no session id and holds every run's settle, so adding it beside the transcript sums would count some spend twice and could not name the sessions the ceiling measures. The launcher already writes each session's result on this host.
- **Built:** `launch::result_cost_micros` (one parser); `orchestrator/actor.rs` reads it with the file's mtime as finish time; `measure` skips the transcript import for an actor session and builds its row per sum (whole cost when finished after the bound, else 0). No result or an unreadable one is estimated like any launch, with one stderr line.
- **Test:** `a_session_run_in_an_actor_trips_the_ceiling` (USD 30 against 25).
- **Known limit:** mtime is the finish time and a result is one lump, so a session spanning a bound or a rewritten file over-counts; the ceiling errs high.
- **Follow-up:** a stderr line repeats each tick for a persistently unreadable result until its record leaves the 2-day window.
