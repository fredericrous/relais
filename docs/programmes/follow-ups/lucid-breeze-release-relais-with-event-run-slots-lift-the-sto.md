+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# release relais with event-run slots, lift the stop, compare the event runs row

## Question

PR #1381 (`feat(slots): show event runs, prove the backlog drains`, merged 2026-12-25, merge commit d18e72fe) is on main but not released. The orchestrator stop that was waiting on it is still on: babysit session 4a8a451a turned it on at 19:32 CET on 2026-12-24 after the event-run overrun in [alpine-bakery](alpine-bakery-event-model-runs-count-against-the-host-session.md). The `event runs` row of `relais slots` has not been compared with a hand count while a real run is alive.

Release relais with this change, lift the stop, then compare the `event runs` row with a hand count while a real event run is alive.

## Look at

- The plan [slots-show-event-runs](../../plans/2026-12-24-slots-show-event-runs.md), its verification table (the pilot row) and its release note.
- `tag-release` for the release steps, and `relais --version` before and after.
- [fleet-orchestrator t23](../fleet-orchestrator/t23-orchestrator-stop-start.md) for how the orchestrator stop is lifted.

## Answer looks like

relais is released with PR #1381 in it, the orchestrator stop is lifted, and a live event run is counted by `relais slots --once` as the hand count says.

## Done when

- The release tag names the commit that contains d18e72fe, and the published artifact is verified.
- The orchestrator stop is lifted and a drive pass starts at least one event run.
- While that run is alive, `relais slots --once` shows `event runs: N of 5 running` with N equal to the hand count. Record both numbers in this ticket's Resolution.
