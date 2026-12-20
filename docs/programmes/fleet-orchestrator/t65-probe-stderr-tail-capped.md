+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The launches probe stderr tail is capped, and the plan says the candidate set is a superset

## Question

Filed from [t50](t50-reap-reports-skipped-launches-timeout.md)'s Resolution.
Two low-priority review points on
[PR #1241](https://github.com/fredericrous/relais/pull/1241). First, a
timed-out `launches` probe puts its whole stderr into the kept-line gate
through `ProbeFailure::line`. Cap that tail so one noisy probe cannot flood
`reap.log`. Second, the plan
`docs/plans/2026-12-20-reap-reports-skipped-launches-timeout.md` should say
that the failed-probe candidate set is a superset of the others. Both are
small; the cap is the only code change.

## Look at

- `crates/relais/src/programme/reap.rs`: `ProbeFailure::line`.
- `docs/plans/2026-12-20-reap-reports-skipped-launches-timeout.md`: the
  candidate-set wording.

## Answer looks like

`ProbeFailure::line` keeps at most a fixed number of trailing stderr lines,
with a test that a long stderr is cut. The plan states the superset relation.
A Resolution names the cap and the plan line it changed.
