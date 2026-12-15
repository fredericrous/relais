---
status: approved
branch: prog/fleet-orchestrator/t45-transient-held-comes-back
repos: [relais]
ticket: relais:fleet-orchestrator/t45-transient-held-comes-back
---
# A hold on a passing cause comes back to the tick by itself

## Picture

```
event run answers `HELD wait: CI pending`  -> backoff 1h,2h,4h,8h,24h -> same event re-run
event run answers `HELD person: sudo`/bare -> final, ticket_held pages (as today)
5 re-runs, still `HELD wait`               -> ticket_held pages once, stops
```

## Phases

### Phase 1: classify and re-run

- `programme/drive.rs`: `hold_class(answer)` reads the last line: `HELD wait: ...` is `Wait`, any other `HELD` (bare, `person`, free text) is `Person`, no `HELD` is none. `wait_backoff_secs(n)` is 1h, 2h, 4h, 8h, then 24h; `WAIT_RERUNS_MAX = 5`. `Entry.waits` counts re-runs. `Decision::Rerun` is a new answer of the cli's `decide`: a finished run whose answer is `HELD wait`, under the limit and past its backoff.
- `cli/programme/drive.rs`: `decide` returns `Rerun` where `drive::decide` says `Skip` and the wait is due; a rerun pushes the old run into `earlier` (so it counts toward the per-day caps and spend), resets `attempts`, and adds one to `waits`. `settle` does not emit `ticket_held` while a wait hold has re-runs left; at the limit it emits once.
- `brief`: the held/ended arm tells the run to end `HELD wait: <reason>` for a passing cause or `HELD person: <reason>`, and no longer says "do not retry" for a wait cause; the DONE arm says to finish the fold when its PR has merged since, and to answer `HELD wait:` while the PR is pending.

### Phase 2: tests

- unit tests for `hold_class`, the backoff, `decide`, `next_attempt` with `Rerun`, and unit-level tests of the same three behaviours (a wait hold is due after its backoff, a person hold never, a wait hold past 5 re-runs is not pending so `settle` pages); `decide` and `settle` are thin wrappers over those, and no pass-level harness exists for a stored model answer.
- Resolution: the classification rule, backoff, limit, and the counts of the store's held verdicts per class.

## Goal
A hold on a passing cause comes back to the tick by itself; a hold on the person does not.

## Code review
architect
