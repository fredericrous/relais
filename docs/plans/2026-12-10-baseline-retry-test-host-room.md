---
status: done
branch: prog/follow-ups/f46-windows-timeout-rerun-flake
repos: [relais]
adrs: [ADR-0010, ADR-0013, ADR-0015]
ticket: relais:follow-ups/f46-windows-timeout-rerun-flake
plan-id: p-01M9F5FB0H1AGN1R8JTJNFEJVA
---
# Baseline retry test: host room

## Review panel

👉 **Decide:** none — approve if a 15 s work budget against a 20 s base timeout covers slow hosts.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** a mutant check that the test still catches a wrong draw; a 0.9 s/call shim measure; step times as offsets.
**Verdicts:** round 1 3 approve-with-changes, 1 approve; round 2 4 approve; 0 carried; words 667 → 815 (×1.22); remove 0, merge 0.
📄 Full reviews: [2026-12-10-baseline-retry-test-host-room.reviews.md](2026-12-10-baseline-retry-test-host-room.reviews.md)

## Picture

```
 today (W = 6 s)                     after (W = 15 s < base timeout 20 s)
 ---------------                     ------------------------------------
 slow host:                          slow host:
 worker + candidate check            worker + candidate check
   --> work > 6 s --> ends Work        --> work < 15 s --> base on demand
       (base never runs)                   (20 s, total only) --> ceiling
```

The work budget grows past a slow host's own work while staying under the
base's timeout, so the test still tells a correct draw from a wrong one.

## Goal

`a_baseline_retry_draws_on_the_total_not_on_work` fails on a slow host
(Windows CI on 2026-11-28; the macOS dev host under load ~60 on 2026-12-01)
with `BudgetExhausted { cause: Work }`. Measured: the run's draw is right;
the test's 6 s work budget is too small for a slow host's own work. Give the
test room on a slow host without making it vacuous, and make its next
failure show when each step started (a stand-in for the work spent: no
`on demand` step means work ran out in the candidate phase).

## Non-goals

- No change to the budgets (`greenlift-policy` `Budgets`), the runner or
  the on-demand base: the probes below show the base's retry is already
  charged to the total only.
- No change to the other timeout-rerun tests.

## Code review

- relais: lang:rust (backend, unix, tui left out: a test-only change, no runtime code or CLI output)

## Behaviour

The test keeps its claim: an on-demand base run longer than the whole work
budget does not end the run `Work`; the attempt ceiling ends it.

- The base check's timeout and the work budget become two named constants
  in the test, `BASE_TIMEOUT_SECONDS = 20` and `WORK_SECONDS = 15`, with a
  compile-time `assert!(WORK_SECONDS < BASE_TIMEOUT_SECONDS)`: the base's
  timed-out run alone outlasts the work budget, so a base charged to work
  would end the run `Work`. A later widening that breaks this does not
  compile.
- The base still sleeps 30 s on its first run, as a third constant `BASE_SLEEP_SECONDS = 30` used in the check's `format!`, with a compile-time `assert!(BASE_TIMEOUT_SECONDS < BASE_SLEEP_SECONDS)` so the base keeps timing out and the retry log keeps existing.
- When the outcome is not the attempt ceiling, the assertion message also
  lists the run's `step` events, one per line as `+<seconds since the first
  event> <name> <detail>`: each events.jsonl line parsed with `serde_json`,
  kept when `event.kind == "step"`, `at` read from the wrapper. A failure
  then shows whether work ran out before the base (no `baseline` step whose
  detail starts `on demand`) or after, without subtracting timestamps.
- The test's comment states the measurement and the invariant.

Cost: the test's wall time goes from about 11 s to about 21 s (the base's
timeout), all of it a sleeping child.

## Phases

- [x] Phase 1 — widen and pin the test: `crates/relais/src/runner/tests/timeout_rerun.rs`

## Decision log

- 2026-12-10 — Probes (temporary `eprintln!` of `Budgets::worked()` and
  `base_in_work()` at each step and at the stop, not committed), on the
  macOS host at load ~13: work before the base 0.6–1.0 s, the base
  10.2–10.3 s in `base_in_work`, work after the base ~10 ms, stop on the
  attempt ceiling. The retry draws on the total; no draw bug.
- 2026-12-10 — With a git shim sleeping per call (as #378): 0.3 s/call →
  work 5.6 s before the base, green; 0.6 s/call → work exhausted at 9.9 s
  with `base_in_work = 0`, red with the CI's exact `BudgetExhausted { cause:
  Work }`. The slow host runs out of work in the candidate phase, before
  the base runs.
- 2026-12-10 — 15 s of work against a 20 s base timeout, because it keeps
  the invariant (work < base timeout) with 5 s of margin and gives 2.5× the
  failing budget; 9 s against 10 s was cheaper but leaves 1 s between a
  correct and a vacuous test.
- 2026-12-10 — The mutant row's expectation was wrong: leaving the base
  in work changes nothing this test can see, since the attempt ceiling
  ends the run before work is read again. Kept the mutant that the test
  does kill (the base's commands clipped by work), because that is the
  test's claim; the take-out already has its own unit test.

## Verification

- Phase 1: shim 0.6 s/call, old test → red `Work` (observed above);
  new test → green, 3 runs, work spent before the base recorded → green
  3/3 (50.4–51.0 s); `worktree · setup` +5.4 s to `on demand` +15.9 s:
  10.5 s of work before the base.
- Phase 1: shim 0.9 s/call, new test → work spent before the base recorded; the per-call cost at which 15 s runs out stated in the Decision log → green; +7.9 s to +23.0 s,
  about 15 s before the base. At 1.2 s/call red `Work` with no `on demand`
  step, so 15 s runs out near 0.9 s/call (6 s ran out near 0.33).
- Phase 1: no shim, new test → green → green, 22.3 s (was ~11 s); the
  three timeout_rerun tests green; clippy `-D warnings` and fmt clean.
- Phase 1: mutant, base's time left in work (temporarily skip the take-out in the `base_run` guard's Drop, not committed), new test → red `BudgetExhausted { cause: Work }` with the `on demand` step present → **stayed green**:
  the attempt ceiling ends the run right after the base, so nothing reads
  work again. The take-out is pinned by the unit test
  `an_on_demand_base_draws_on_the_total_and_is_taken_out_of_work`.
  Second mutant, the base's view drawing on work (`Draws::WorkAndTotal`
  in `base_run`) → red `Blocked { BaselineUnrunnable }` ("timed out (20s
  wall limit)" after 14 s), `on demand` step listed: the test's claim is
  the clip, and it holds only while work < base timeout, now asserted.
- Phase 1: Windows CI job `test (windows-latest)` green three times in a
  row on the PR (first run, then two job reruns), `conclusion` read each
  time → observed after the push, on the PR's checks; the PR body lists the
  three attempts.

## Implementation review

- implementation-review (opus): approve-with-changes → approve on delta; fixed: Resolution no longer claims Windows runs before the push (merge gate). 116k, 48 s.
- lang:rust (sonnet): approve; fixed: signed float offsets, clearer empty text. 98k, 45 s.
- deliberate: delta low "empty text names the wrong cause" kept, it names the two likely causes and the rust seat asked for it.

## Outcome

Test-only: 15 s of work against a 20 s base timeout and a 30 s sleep, const
asserted; failures list step offsets. The draw was right; the take-out
half is a unit test's, the clip half is this test's.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=56c58bd206a9 -->
