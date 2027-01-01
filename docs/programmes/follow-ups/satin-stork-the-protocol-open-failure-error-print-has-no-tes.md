+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the --protocol open-failure error print has no test of its escaping

## Question

Filed from the leftovers of [upbeat-yarn](../fleet-orchestrator/upbeat-yarn-an-error-that-ends-a-command-escapes-control-cha.md) (greenlift PR #1917, merged as 2f63ed09b2). The `--protocol` open failure prints through the same ending-error path as the other errors, so it should escape control characters the same way. The upbeat-yarn session checked this by review only and did not run it. Add a test that makes the `--protocol` open fail on a path holding an ESC, and check that no raw ESC reaches stderr.

## Look at

- `crates/greenlift/src/cli/mod.rs` and `ctx::ending_error`, the escape rule the upbeat-yarn fix uses.
- The `--protocol` open-failure path, and where its error text is printed.

## Answer looks like

A test runs the `--protocol` open on a path holding an ESC and finds no raw ESC on stderr, and it fails when the escape is removed. Or a Resolution that names the print as outside the ending-error path, with the code that shows it.
