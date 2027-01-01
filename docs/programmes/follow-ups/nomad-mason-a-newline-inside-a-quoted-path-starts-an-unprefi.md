+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a newline inside a quoted path starts an unprefixed line in an ending error

## Question

Filed from the leftovers of [upbeat-yarn](../fleet-orchestrator/upbeat-yarn-an-error-that-ends-a-command-escapes-control-cha.md) (greenlift PR #1917, merged as 2f63ed09b2). In an ending error, a newline inside a quoted path starts a bare line with no `greenlift: ` prefix. The fix keeps line breaks, so the line after the break is not prefixed. Low; read from the code, not reproduced.

## Look at

- `crates/greenlift/src/cli/mod.rs` and `ctx::ending_error`, the print the upbeat-yarn fix changed.
- How a quoted path reaches the error text, and where its line breaks are kept.

## Answer looks like

An ending error whose quoted path holds a newline either prefixes every line it prints or escapes the newline, with a test that compares the whole stderr output.
