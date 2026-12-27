+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The ceiling mismatch warning wraps at 80

## Question

The warning that a node's budget differs from the shared ceiling is one line
of more than 150 characters. Wrap it at 80 columns. Low priority.

Filed by the fold of icy-deer (PR #1481), from its leftovers.

## Look at

- `crates/greenlift/src/shared_state/switch.rs` and its callers in
  `crates/greenlift/src/cli/orchestrator.rs`.

## Answer looks like

The warning prints in lines of at most 80 columns, with a test.

## Resolution

gist: the ceiling mismatch warning prints as four lines of at most 80 columns

`fleet_figures` breaks the warning at fixed points, with the
`greenlift orchestrator start` command alone on its line. A test with the
widest figures (`i64::MAX` micro-USD) holds every line to 80 columns and fails
on the old one-line text. Plan:
`docs/plans/2026-12-27-ceiling-warning-wraps-at-80.md`.
