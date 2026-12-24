+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = ["mighty-flurry-cap-concurrent-headless-runs-by-load-and-find-wh"]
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

## Handoff

2026-12-24: held, the code is written and not accepted. Run
`run-66366542a4d86-17261` ended `budget_exhausted`.

Until mighty-flurry's pull request has merged, a judgement run does not relaunch
this ticket: it ends `HELD wait: mighty-flurry not merged`, which the tick asks
again later. The `blocked_by` above only documents the order: this branch makes
the ticket read as in flight, and `origin/main` does not carry the line.

- **Decided** (decided-by: agent, ADR-0080): event runs get their own host cap, of
  the same size as the session cap, built by the ticket mighty-flurry (ADR-0022,
  its plan `2026-12-24-cap-event-runs-by-load.md`). Its session agreed to the
  split. A backlog drains a few runs a pass under that cap, not as one run per
  map: attempts, retries and `HELD` answers are kept per event.
- **This ticket's part**: the `event runs: 4 of 5 running` row of `relais slots`,
  the test that lifts a stop over 25 queued events, and the docs. Plan:
  `docs/plans/2026-12-24-slots-show-event-runs.md`, panel passed.
- **On this branch**: the plan, the docs and the candidate as
  `docs/plans/2026-12-24-slots-show-event-runs.candidate.patch`, a file because
  it needs mighty-flurry's code, which was not on origin. The docs, the feature
  rules and the `changes/` note already describe the row and the cap, and neither
  is in this tree's code: merge nothing from here before mighty-flurry has merged
  and the patch is applied.
- **What the run showed**: attempt 1 passed fmt, clippy, the cycle checks, the
  plugin tests, and the new backlog and viewer unit tests. `cargo test` then
  stopped at `twenty_parallel_claims_exit_zero_and_write_one_value` (the claim
  lock stayed held for 2 s), a test the change does not touch, green on the base
  and in a rerun of its file. The new `slots_once` tests come later in the order;
  the worker reports that file green on its own. Attempt 2 changed nothing and
  ran out of wall time in `cargo test`, after long waits for host slots.
- **Next**: once mighty-flurry has merged, rebase on `origin/main`, then
  `git apply --3way` the patch and delete the file. On its commit b358cc0817 only
  `crates/relais/src/cli/programme/capacity.rs` conflicts: `cap_and_live` became
  `count() -> HostCount`, with a new line when there is no slot manager. Keep
  `read_event_runs` as the one reading both use, and let the drive print that
  line. Then run the
  checks, the plan's pilot and the implementation review of the applied code
  (`implementation-review` and the four declared profiles), and land. The patch's
  base blobs come from a local snapshot commit: in a clone without them `--3way`
  fails, so use `git apply --reject`, or work on this Mac.
- **To fix while applying it** (review of the patch, 2026-12-24):
  - `read_event_runs` returns the no-slot-manager reason as data and prints
    nothing, since the live viewer calls it behind its full screen; `--once`
    prints it. An unusable slot pool leaves the row out instead of reading `of 1`.
  - An unlistable `drive` directory is its own variant of the reading, not a path
    comparison, with its own warning text (no run is counted).
  - `--once` writes its warnings with `writeln!` and ignores a closed stderr;
    `eprintln!` panics there.
  - A bad headroom value is said once before the full screen opens, and the
    unreadable count points to `relais slots --once` when the width allows.
  - Put the shared reading where `slots` and `capacity` can both import it, as
    `host_slots.rs` asks.
  - The backlog test does not pin the load reading: check that mighty-flurry's
    fixture does, or a busy host starts 0 runs. It ran over 60 s there.
