+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Gate the ADR-0006 §1 suspend rule on the awake clock

## Question

Filed from blue-factory t30's Resolution (2026-12-15, PR #1071). `work` is now
charged on the awake clock, so a host suspend no longer consumes it. ADR-0006
§1's v0.76.0 rule still maps a `work` stop with a minute or more of suspend to
errored and prints "host suspended N min" (`runner/live_trial.rs`,
`machine.rs` `work_budget_detail`). On a host with a sleep-counting clock such
a stop is now a genuine exhaustion of awake work. t30 kept the rule as the
guard for a host with no sleep-counting clock. Should it apply only there, and
settle such a stop as rejected (the arm's) where the awake clock is read?

## Look at

- plan `docs/plans/2026-12-15-awake-clock-work-budget.md` and PR #1071;
- ADR-0006 §1, ADR-0015 (`execution.resource-budgets`, amended by #1071);
- `ledger/clock.rs` (the clock with no awake reading), `live_trial.rs`
  `budget_outcome`, `machine.rs` `work_budget_detail`;
- the runner test `a_work_stop_after_a_host_suspend_names_the_suspend`.

## Answer looks like

A decision in the Resolution, and if the rule is gated: the change with tests
for both clocks, and ADR-0006 §1 amended. blue-factory t33 reads the cause
mapping as this leaves it.
