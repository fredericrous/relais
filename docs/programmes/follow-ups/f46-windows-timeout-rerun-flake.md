+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A baseline retry runs out its work budget on Windows CI

## Question

On PR #640's CI (run 46089638652, 2026-11-28),
`runner::tests::timeout_rerun::a_baseline_retry_draws_on_the_total_not_on_work`
failed on `windows-latest` with `BudgetExhausted { … cause: Work { suspended_ms: 0 } }`
instead of the attempt-ceiling stop. The rerun of the same job passed. The
test gives the run `limits.wall_seconds = 6`; the base check sleeps 30 s
under a 10 s timeout, then passes on its retry. On a slow Windows runner, the
worker's own time and the rerun's bookkeeping seem to use up the 6 s work
budget before the attempt ends. Is the budget too tight for the slowest CI
host (#378 already widened it once), or does part of the baseline retry
still draw on work instead of on the total?

## Look at

- `crates/relais/src/runner/tests/timeout_rerun.rs:136-175`, the test and its
  `wall_seconds = Some(6)`.
- `911f5d343 test(runner): room for work on a slow host (#378)`, the last
  widening.
- The work and total budget split in `crates/relais/src/runner` (ADR-0013
  suspended time).

## Answer looks like

Either a measured fix (the base's retry time shown to land on the total, with
the work budget widened to fit the slowest observed host), or a fix to the
draw if part of the retry is charged to work, each passing the Windows job
three times in a row.

## Resolution

gist: the budget was too tight, not the draw; the test's work budget is now 15 s against a 20 s base timeout, pinned at compile time.

The base's retry draws on the total only. Probes of `Budgets::worked()`
and `base_in_work()` on the macOS host: work before the base 0.6–1.0 s,
the base 10.2–10.3 s taken out of work, the stop on the attempt ceiling.
The slow host runs out of work in the candidate phase, before the base: a
git shim at 0.6 s a call reproduces the CI's exact
`BudgetExhausted { cause: Work }` with no base run. The same flake hit
the macOS dev host under load ~60 on 2026-12-01 (inbox orphan line).

The test now names `WORK_SECONDS = 15`, `BASE_TIMEOUT_SECONDS = 20` and
`BASE_SLEEP_SECONDS = 30`, with `const` asserts that keep
work < base timeout < sleep, and its failure message lists the step
times (`+<s> <step>`). 15 s holds up to about 0.9 s a git call (6 s ran
out near 0.33 s); the test takes about 22 s instead of 11 s. A mutant
whose base draws on work goes red; leaving the base's time in work is
invisible here (the ceiling ends the run first) and is pinned by
`an_on_demand_base_draws_on_the_total_and_is_taken_out_of_work`.

Plan: `docs/plans/2026-12-10-baseline-retry-test-host-room.md`. The
Windows job runs three times on the PR (the first run, then two job
reruns), and the PR merges, closing this ticket, only when all three read
`conclusion: success`; the PR body lists the attempts.
