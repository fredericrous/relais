+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# Event model runs count against the host session cap

## Question

On 2026-12-24 at 18:16 UTC the orchestrator stop was lifted on relais 0.120.0, which ships umber-mirror: one session cap for the host (cap + 2 = 5). The cap held for ticket sessions: 4 were live, ticket claims checked with `relais programme holders`. But within about 7 minutes the tick's drive also started 25 `claude -p "You are a model run of the relais tick for programme …"` event runs: 14 for follow-ups, 4 for agents-many-nodes, 4 for relais-modularise and 3 for fleet-orchestrator. They handled the events that had queued up while the stop was on. Load averages went 171/334/455 (15/5/1 min) and `relais slots` showed 2 of 3 slots shut on `load 459 >= 14`. At 19:32 CET the babysit session 4a8a451a turned the stop back on.

1. How do event model runs share the host cap: do they count as sessions, or get their own small cap?
2. How is a backlog released after a long stop: drained a few at a time, or batched as one run per map?

## Look at

- `drive` in `crates/greenlift-programme/src/programme/drive.rs`: one fresh model run per event.
- `judge` in `crates/greenlift-programme/src/programme/capacity.rs`.
- `relais slots` and `relais programme holders`.
- `mighty-flurry-cap-concurrent-headless-runs-by-load-and-find-wh.md`, which caps headless runs by load in general. This ticket is the event-run path and the backlog after a stop.
- `f210-event-run-cannot-relaunch.md` and `f221-rearm-held-events.md`, for how held events are re-armed.
- Evidence: 25 event runs in 7 minutes against a cap of 5, load 459 (2026-12-24).

## Answer looks like

Event model runs are counted against a cap, the host's or their own, and the choice is recorded with its reason. A backlog of queued events after a stop is released a few at a time, or one run per map, with a test that lifts a stop over 25 queued events and starts no more runs than the cap.

## Done when

- A drive over a backlog of events starts no more model runs at once than the cap, with a test.
- `relais slots` shows the event runs it counts.
- The release of a backlog is described in the drive docs.

## Resolution

gist: event model runs have their own host cap (built by mighty-flurry, ADR-0022); `relais slots` now shows them as `event runs: 4 of 5 running`, and a test proves a 25-event backlog drains under that cap.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/alpine-bakery-event-model-runs-count-against-the-host-session.md

1. **Their own cap, not session places.** Event runs have a count of their own, the same size as the session cap (slot cap plus headroom). A run that finishes a ticket must not wait for another ticket's session to end. The cap and its load gate are [ADR-0022](../../../.adr/records/0022-one-event-run-cap-for-the-host.md), landed by the ticket [mighty-flurry](mighty-flurry-cap-concurrent-headless-runs-by-load-and-find-wh.md); this one adds no second cap.
2. **A few at a time, not one run per map.** Queued events stay pending, and each pass starts runs only for the free places. Attempts, retries and `HELD` answers are kept per event; one batched run would lose which ticket failed.

Landed here: the row in `relais slots`, read by the function the drive's cap uses (`crates/relais/src/cli/event_runs.rs`), the backlog test (`a_backlog_left_by_a_stop_drains_under_the_event_run_cap`), and the drive docs. Plan: [slots-show-event-runs](../../plans/2026-12-24-slots-show-event-runs.md).
