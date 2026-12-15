---
status: done
branch: prog/blue-factory/t30-build-awake-work-budget
repos: [relais]
adrs: [ADR-0010, ADR-0006]
ticket: blue-factory:blue-factory/t30-build-awake-work-budget
plan-id: p-01M9VTXZD377BT2D4MJEQ9SA9J
---
# Charge work and waits on the awake clock

## Review panel

👉 **Decide:** none — approve if keeping ADR-0006's rule as written (a known mislabel after a sleep, filed as a follow-up) is acceptable.
📍 relais · 1 phase · 1 PR · 1 release · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** one shared clock mark for work, more sleep-in-wait and base-run tests, release-note text.
**Verdicts:** 4 approve-with-changes twice; 11 carried into implementation; words 756 → 1038 (×1.37, review fixes and tests); remove 0, merge 0.
📄 Full reviews: [2026-12-15-awake-clock-work-budget.reviews.md](2026-12-15-awake-clock-work-budget.reviews.md)

## Picture

```
 wall:   |--work--|==== host sleep ====|--work--|
 awake:  |--work--|                    |--work--|
 today:  work charged 100%  | waits charged 100%  | total 100%
 after:  work charged awake | waits charged awake | total 100% wall
```

The picture shows one run with a host sleep: work and both waits skip the
sleep, and total keeps it.

## Goal

G2 of the blue-factory programme: a run should end on what the code did, not
on a lid closed in the middle of it. Today a host sleep is charged to `work`
and to both wait budgets, because they read the wall clock, so a run that
slept ends `wall_clock` (4 of 72 stops, t26) or `blocked` on a wait budget
(4 of 67 blocks, t31) with nothing wrong in the work. After this change
`work` and both wait budgets are charged on the awake clock, and `total`
stays on wall time: a host sleep consumes `total` only, so `total` is still
the end-to-end cap and the only promise of when a run ends.

## Non-goals

- `total` stays on wall time (t26 rejected the awake clock for it).
- The `waiting_for_slot` event's `waited_s` stays wall time.
- ADR-0006 §1's v0.76.0 rule (`work` stop with a minute or more of suspend
  maps to errored) is not touched: it stays as the guard for a host with no
  sleep-counting clock. On a sleep-counting clock a `work` stop now seldom
  carries suspend, so the rule seldom fires; whether it should be gated off
  there is left to the recount (see the Decision log).
- The stop identifier `budget_exhausted (wall_clock)` keeps its name:
  renaming it would break consumers. Its doc comment and the ADR text say it
  counts awake work seconds.
- The release and the recount a week later are other steps.

## Code review

- relais: backend, lang:rust (unix and tui left out: no command-line surface changes)

## Behaviour

On a clock that reads both `awake_millis` and `continuous_millis`
(`SystemClock`, the test `SleepingClock`); `gap` below is
`continuous - awake`, the host's sleep:

- `Budgets::worked` and `work_remaining` charge
  `now - work_started.at - waited_in_work - suspended`, floored at 0, where
  `suspended` is the sleep inside the work window outside charged waits and
  base runs (the same quantity `suspended_ms` reports, floored at 0). The
  check clip then agrees with `procs::wait_for_exit`, which already times on
  `Instant`.
- `work_remaining`, `worked` and `suspended_ms` read one `self.mark()` (the
  clock's reading and the sleep gap together) and share one helper for the
  charge, so a sleep landing between two reads cannot split them and the
  three cannot disagree. `worked` gains the floor at 0 it lacks today.
  `Budgets::exhausted` reads `work_remaining`, so it follows.
- `total_remaining` is unchanged.
- `Budgets::charge_wait` charges the wait's own budget (admission, disk, and
  the admission stall branch) with `waited - (now.gap - from.gap)`, each
  floored at 0. `waited_in_work` and `gap_in_waits` keep the whole wait, so
  the wait stays out of `work` and the sleep is not subtracted twice.
- On a clock with no awake reading (`WallClock`, the trait defaults) every
  gap is 0 and nothing changes.
- ADR-0010 §1 and §2 read: "work and the wait budgets are charged on the
  awake clock: a host suspend consumes `total` only", with the reasons (t26's
  count of 4 of 72 wall-clock stops, t31's 4 of 67 wait blocks since 11-16
  that held a sleep).

## Phases

- [x] Phase 1: awake accounting and its tests in
  `crates/greenlift-policy/src/policy/budgets.rs`, the run-level tests in
  `crates/relais/src/runner/tests/budgets.rs`, the `wall_clock` doc comment in
  `crates/relais/src/runner/machine.rs`; the ADR amendment in
  `.adr/records/0015-a-moving-host-slot-line-outlives-the-admission-budget.md` (the record carrying the key) and
  `.adr/records/0010-runs-consume-machine-resources-through-explicit-budgets.md`;
  the release note fragment `changes/awake-clock-work-budget.md`, which says a run a sleep ends now stops on `total`, not `wall_clock`, and that `wall_clock` counts awake work seconds. One commit
  for code and tests, one for the ADR and fragment.

## Verification

Unit tests in `budgets.rs` on `SleepingClock`:

1. work: limits work 100 s, total 1000 s. Begin work, advance 60, sleep 300,
   advance 30: `work_remaining` is 10 s and `exhausted()` is `None`; advance
   10 more: `Exhausted::Work`. Before the change the sleep alone exhausted it.
2. the same run with total 200 s: after the sleep `exhausted()` is
   `Some(Total)`, so the sleep ends the run on `total`.
3. admission wait: admission limit 100 s, a wait that sleeps 300 s then
   ticks: `waited(Admission)` is 0 and `exhausted()` is `None`; a wait of 60 s
   awake plus a sleep of 300 s charges 60 s.
4. the same sleep with total 200 s ends `Total`.
5. the disk wait pair of 3 and 4.
6. the moving (stall) admission wait: the sleep is not charged to
   `admission_overrun`.
7. a sleep inside a wait before work leaves `work_remaining` full; a sleep
   inside a wait in work plus a separate sleep outside it is subtracted once
   from work and once from the wait; a sleep inside a base run is not
   subtracted twice.
8. the existing `suspended_ms` tests stay green; a `ManualClock` run (work
   100 s, advance 100) gives `Exhausted::Work` as before, and a clock on the
   trait defaults charges exactly as before.
9. a wait where `now.gap < from.gap` charges the whole wait, never a
   negative amount.
10. the exit status and stop reason of a run that slept are pinned: a
   `work` stop with a sleep under the new accounting is the same
   `budget_exhausted` outcome the machine maps today.

`cargo test -p greenlift-policy`, then the project gate at commit.

## Real clock check

No test can make `SystemClock` sleep; the real-host proof is the recount.
The awake path is guarded by the existing real-clock test in
`crates/greenlift-ports/src/clock.rs` and by the
`runner` budget tests (`crates/relais/src/runner/tests/budgets.rs`), run with
`cargo test -p relais budgets`; a week after the release the recount passes when no
`wall_clock` stop on `work` carries `suspended_ms` of a minute or more.

## Decision log

- 2026-12-15, agent in a programme drive (ADR-0080 does not apply: the
  verdict is t26's and t31's): the subtraction is computed from
  `suspended_ms`'s own quantity so work and `suspended_ms` cannot disagree.
- 2026-12-15, accepted gap (backend, high): ADR-0006 §1's rule still maps a
  `work` stop with a minute or more of suspend to errored, and now such a
  stop is a genuine work exhaustion. The ticket keeps the rule as written,
  so the mislabel stays until the recount decides; the closing report files
  the follow-up.

## Observed

`cargo test -p greenlift-policy` and `cargo test -p relais budgets` pass on the
final tree. Items 1-9 are the unit tests in `budgets.rs`
(`a_host_sleep_does_not_spend_the_work_budget`, `..._ends_the_run_on_the_total`,
the admission, disk, moving-wait, pre-work, base-run, backwards-gap and
no-awake-reading cases). Item 10: `a_work_stop_after_a_host_suspend_names_the_suspend`
(240 s wall with 120 s asleep still stops on `work` and keeps the ADR-0006 text)
and `a_host_suspend_alone_is_not_a_work_stop` (120 s all asleep ends on the red
check, not `wall_clock`). The exit status of a budget stop is `5` for every
`BudgetExhausted` (`cli/outcome.rs`) and is unchanged: deliberate, no new
test. The `total` message carrying suspended seconds was carried, not built.

## Implementation review

- implementation-review: approve-with-changes; doc comment, plan record, tests firmed and helper shared; exit-status test deliberate.
- code-review backend: approve-with-changes; lock-then-mark, sleep-only test, terminal asserted; follow-up ticket for ADR-0006 §1 named in the report.
- code-review lang:rust: approve-with-changes; `suspended_ms` shares `asleep`, `SeqCst` kept as spelled, test given a real advance.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=116ffb659a2f -->
