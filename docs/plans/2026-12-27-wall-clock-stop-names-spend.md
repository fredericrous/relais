---
status: done
branch: prog/follow-ups/wooden-sled-a-host-slot-wait-still-spends-the-run-s-wall-clo
repos: [relais]
adrs: []
ticket: relais:follow-ups/wooden-sled-a-host-slot-wait-still-spends-the-run-s-wall-clo
plan-id: p-01MATMZ67G8CBWYQF8XX1N4S6M
---
# The work-budget stop names what spent it

## Review panel

👉 **Decide:** none — approve if the queue line, not the charging, caused the misreading.
📍 relais · 3 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** overlap counted once; `other` part; spend also listed after host sleep.
**Verdicts:** 4 approve-with-changes, then approve; 7 carried; words 599 → 777 (×1.30).

## Picture

```
one run's clock
|-- worker --|..line..|------- checks -------|..line..|-- checks --| stop
   work              work                              work
                                                          |
  today: "spent by the run"                               v
  after: "checks 56 min, workers 4 min, review 0 min; longest check …"
  `..line..` = host-slot wait: total only, never work (unchanged)
```

After this plan the stop line says which parts spent the budget.

## Goal
A run that stops on the work budget says what spent it (workers, checks, review,
longest check), so a queue line near the stop is not read as the cause.

Measured on the two held runs (reading 2 of the ticket): no host-slot wait was
charged to `work`:

| run | workers | checks | of which `pre-commit-cargo-test` (two tries) | setup, other | excluded waits |
| --- | --- | --- | --- | --- | --- |
| run-66380adcb3f7f-9be9 | 0 s | 3589 s | 3462 s (1802 timed out, 1660 cut) | 11 s | about 2165 s |
| run-66382232adb06-d9ca | 244 s | 3338 s | 3163 s (1803 timed out, 1360 cut) | 18 s | about 2360 s |

`still queued for host_slot` came after: the next command joined the line with
no work left.

## Non-goals
No change to any budget's charging, limits, check timeouts or retries, or the
`total` stop detail (ticket satin-fable).

## Code review
- relais: backend, lang:rust, unix (tui left out: one stderr line's wording)

## Behaviour
- Every `wall_clock` stop detail names the spend; for a run not explained by
  host sleep it reads:
  `the work budget is exhausted (spent by the run: checks 56 min, workers 4 min,
  review 0 min; longest check `amont run --stamp pre-commit-cargo-test` 52 min
  in 2 tries); raise …`. Whole minutes. The host-suspended text keeps its wording and
  advice, with the same spend list added.
- The longest check is the command with the most awake time summed over its
  tries; `in N tries` shows when N > 1. Setup steps are not checks. A holdout
  counts under checks but is never named. The command is on one line (as
  `one_line` in `verify/run.rs` does), cut at 60 characters with `…`. With no
  named check the clause is absent.
- Work in no part (setup, package child runs, runner overhead) shows as
  `other N min` when it is at least 1 min.
- Spenders that overlap on one account (parallel holdouts or nodes) charge the
  union of their time once, to the first one open, so the parts do not add up
  past the work done.
- The `limit_reached` evidence carries the same figures in milliseconds under
  `spent`.
- When the budget a queue tick finds spent is `work` (host slot or disk, for a
  check or a worker), the `admission_queue_ended` reason reads `the work budget
  is already spent (this wait is not charged to it); still queued for …`,
  keeping the class and position, or the disk figures. Other budgets keep
  today's text.

## Phases
- [x] Phase 1 — `Budgets` records time per spender: a drop guard timing its own
  awake elapsed (clock less host sleep), started after the slot or lease grant
  so no wait is inside it and another thread's wait cannot shrink it; nothing
  before work begins or on a total-only view:
  `crates/greenlift-policy/src/policy/budgets.rs`. Taken in the check attempt,
  not for `CheckRole::Setup`, in `crates/greenlift-verify/src/verify/run.rs`
  (holdouts unnamed, `crates/greenlift/src/runner/holdouts.rs`), and around
  each worker and reviewer launch in `crates/greenlift/src/runner/launch.rs`.
- [x] Phase 2 — the stop detail and evidence name the spend, the queue lines say
  the budget was already spent, each with a test:
  `crates/greenlift/src/runner/machine.rs`,
  `crates/greenlift/src/runner/engine.rs`,
  `crates/greenlift/src/runner/launch.rs`,
  `crates/greenlift-verify/src/verify/heavy.rs`,
  `crates/greenlift-verify/src/verify/heavy/tests.rs`,
  `changes/wall-clock-stop-names-spend.md`.
- [x] Phase 3 — the ticket's Resolution with the measured split:
  `docs/programmes/follow-ups/wooden-sled-a-host-slot-wait-still-spends-the-run-s-wall-clo.md`.

## Decision log
- 2026-12-27 — reading 2 of the ticket, from both runs' events. The split above.

## Verification
- Phase 1: scripted-clock tests: a spender after a host-slot wait holds only the
  awake work; another thread's wait leaves it unchanged; two overlapping 10 min
  spenders record 10 min.
- Phase 2: a scripted run whose checks spend the work limit → the detail names
  checks and the longest one on one line even when its argv holds a newline;
  worker and reviewer launches show under `workers` and `review`; the evidence
  carries `spent` in milliseconds; a holdout's argv appears in neither; a queued
  command with `work` spent says so; a stop after host sleep keeps the spend list. `cargo test` for the touched crates passes.

## Outcome
Implemented as planned, plus one wording added at review: a package run's stop
reads "spent by this package", and the evidence carries `spent_by` (`run` or
`package`), because a package's list leaves out what earlier packages took.
SPEC §9 documents `spent` and `spent_by`. `cargo test` for `greenlift-policy`,
`greenlift-verify` and `greenlift` `budgets` passed; the push gate runs the suite.

Observed on 2026-12-27, on the scripted-clock runs of the real engine:

| input | expected | actual |
| --- | --- | --- |
| two 120 s setup steps, a 60 s worker, a 120 s check, work limit 400 s | stop line names each part and the longest check, on one line | `spent by the run: checks 2 min, workers 1 min, review 0 min, other 4 min; longest check` `sh -c echo …` `2 min`; `checks_ms` 120000, `workers_ms` 60000, `other_ms` 240000, command cut at 60 characters |
| a 180 s reviewer, then a failed check | counted under review | `review_ms` 180000 |
| a gated worker of 180 s | counted under workers | `workers_ms` 180000 |
| a check queued 30 s or more for a seat, then run | queue time not counted as checks | checks spend 0 |
| a worker, then a check, queued with work already spent | the line says the wait was not charged | `the work budget is already spent (this wait is not charged to it); still queued for …` at position 1 |
| a package run out of the root's work budget | scoped to the package | detail contains `spent by this package: ` |

## Full reviews (reference)
Round 1 (sonnet): backend 63k/70 s, lang:rust 43k/59 s, tui 44k/41 s, unix 37k/40 s, all
approve-with-changes. Round 2: backend 69k/55 s, lang:rust 54k/27 s, approve-with-changes.
Codex (high effort): approve-with-changes, one high (host sleep), applied. Backend delta: approve.

Carried into implementation:
- Parts can exceed the work charged when another thread waits; floor `other` at 0 (backend, lang).
- Rank the longest check by each try's own time, not its share of an overlap (backend).
- Assert: setup under `other`, tries summed (`in 2 tries`), the 60-character cut, the worker
  queue line, `other N min` (backend, lang).
- Scope each guard tightly around the process or backend call, both gated and ungated; log
  parsing, tree scans and settlement are `other` (codex).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=699ea37b20f2 -->

## Implementation review
- implementation-review (opus): approve after two Deltas; fixed: results, `spent_by`, SPEC, setup under `other`; 123k+55k+67k, 149 s.
- backend (sonnet): approve; fixed: gated-worker and queued-check tests, doc comment; 100k+40k+32k, 156 s.
- lang:rust (sonnet): approve; fixed: `mark()` under lock, `SpendScope` enum, doc comment; 74k+26k+36k, 61 s.
- unix (sonnet): approve; deliberate: check argv shows in the stop line, `check_started` already records it in full; 53k, 22 s.
- deliberate: no feature file owns the budget account (drift note), outside this ticket.
