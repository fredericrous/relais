+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The ceiling warning test has two similar closures

## Question

The test that holds the ceiling mismatch warning to 80 columns (filed by the
fold of cosmic-spring, PR #1526) builds two closures that differ only in a
small step. The code review left them as written. Merge them into one helper,
or keep them and say why, without changing what the test asserts.

Filed from the leftovers of cosmic-spring (PR #1526, merged as d16e0c36), by
the fold of its answer.

## Look at

- The test for `fleet_figures` in `crates/greenlift/src/cli/orchestrator.rs`
  (or the shared-state tests that call it).

## Answer looks like

One closure or helper builds the two cases, the test still runs with
`i64::MAX` micro-USD and still fails on the old one-line text, and
`cargo test` for the crate passes.
