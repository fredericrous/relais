+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# An inspect run waited 7244 s for a host slot to verify nothing

## Question

An inspect run (changed 0 files, run-662f187d14ff2-40d1) still verified with `amont run --stamp pre-commit-cargo-test` and spent 7244 s in the host slot queue until `budget_exhausted`, with its worker report already written. Check whether a no-change run needs the full repository gate, and keep the worker result readable when verification exhausts the budget.

## Look at

- `docs/programmes/follow-ups/f216-inspect-run-repairs-after-report.md` for the neighbouring inspect-run case
- The verify step of the runner for `kind: inspect` runs

## Answer looks like

Whether an inspect or no-change run skips the full gate, and a fix that keeps the report readable on `budget_exhausted`.

## Done when

- A no-change run does not queue for the full gate, or the reason is recorded.
- The worker report stays readable after budget exhaustion, with a test.
