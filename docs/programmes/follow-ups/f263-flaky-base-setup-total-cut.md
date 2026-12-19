+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Steady the windows flake in the base-setup total-cut budget test

## Question

`runner::tests::budgets::a_base_setup_step_cut_off_by_the_total_ends_on_the_total`
failed once on `test (windows-latest)` for PR #1209 (run 50455923870,
2026-12-19, head 419113c6) with `the base's setup was the cut step`
(`crates/relais/src/runner/tests/budgets.rs:995`). The PR did not touch the
runner, and a rerun of the same job passed with no change. The test races a
setup step against the total budget, so a slow Windows runner can let the
step end on its own before the total cuts it. What makes the cut
deterministic, so the test cannot pass or fail on runner speed?

## Look at

- `crates/relais/src/runner/tests/budgets.rs`, the test and its fixture.
- Commit ec27dd3e3 (`fix(budgets): share one sleep reading, firm tests`), an
  earlier firming of the same tests.
- The failed job's log: `gh run view 50455923870 --repo fredericrous/relais --log-failed`
  (attempt 1).

## Answer looks like

The test holds the setup step until the total has fired (a step that waits on
a signal, or a total far shorter than the step's sleep with a wide margin),
and 20 repeated runs of the test pass, in a PR whose CI is green on all three
platforms.
