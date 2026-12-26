+++
type = "task"
mode = "afk"
status = "open"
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
