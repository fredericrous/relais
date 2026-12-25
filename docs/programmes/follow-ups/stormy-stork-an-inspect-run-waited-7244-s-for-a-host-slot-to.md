+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: an unchanged inspect run skips the setup and the checks when no criterion reads one, and one that ends out of budget names its report file.

decided-by: agent (ADR-0080)

A no-change inspect run does not need the full gate. Its bare criteria are
settled by the report, and a red check on the base's own tree is the base's
failure, so the checks could not change the answer. The run in question queued
9 times (the setup and 8 commands) for two hours. It now skips all of them,
says `checks_not_needed` in its events and on its receipt, and takes no host
slot. A criterion that names a `check`, a test, an amont gate or a holdout
keeps the checks, even an optional one; a cached base's outcomes are still used.

A run that ends `budget_exhausted` keeps `attempt-<n>-result.txt` as before,
and its detail now gives the path: on stderr, in the outcome message and in
`relais explain`. Tests:
`an_unchanged_inspection_no_criterion_reads_runs_neither_setup_nor_check`,
`an_inspection_out_of_budget_names_the_report` and, through the binary,
`an_inspection_out_of_budget_names_its_report`.
Plan: `docs/plans/2026-12-25-inspect-skips-unused-checks.md`.
