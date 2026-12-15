+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The `total` budget stop reports the suspended seconds

## Question

Filed from blue-factory t30's Resolution (2026-12-15, PR #1071), a review item
carried, not built. Since #1071 a host sleep is charged to `total` only, so a
`total` stop is where a long suspend now shows. Its message does not report
the suspended seconds, while a `work` stop's does. Add them to the `total`
stop's message.

## Look at

- PR #1071 and plan `docs/plans/2026-12-15-awake-clock-work-budget.md`;
- `crates/greenlift-policy/src/policy/budgets.rs` (`suspended_ms`,
  `total_remaining`) and the stop messages in `machine.rs`.

## Answer looks like

A `total` stop after a `SleepingClock` suspend names the suspended time, with
a test; no change to which budget stops.
