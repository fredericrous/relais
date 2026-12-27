+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the full suite on main after #1543 is green, or names its red test

## Question

PR #1543 (greenharness/greenlift) merged after its full suite was not re-run on
the rebased base. Before it, 5576 tests passed and one failed: a
`greenlift-verify` timing test the branch does not touch, which passed 5 of 5
when run alone. Run the full suite on greenlift's main at or after
`3713e66d4c`. If it is red, name the failing test and file it as a red-main
follow-up.

## Look at

- The CI run for greenharness/greenlift's default branch at `3713e66d4c`
  (read the run's `conclusion` explicitly).
- The `greenlift-verify` timing test named in PR #1543's report.

## Answer looks like

A recorded result for the full suite on main: its run id and `conclusion`. If
green, the ticket closes with that result. If red, the failing test is named in
the Resolution and a follow-up ticket names it.
