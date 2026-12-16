+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The session_in_argv test ignores the result of child.kill()

## Question

PR #1097 (f65) added a test to `session_in_argv` that spawns a child, checks the
session id is found, then checks it is gone once the child is reaped. The test
ignores the result of `child.kill()`. If the kill fails, the test can report a
wrong verdict or fail with no clear reason. Should the result be asserted, or
the test should exit with a message naming the failed kill?

The reviewer rated it low. f65 left it as is so the reviewed tree did not change
and no second review was needed.

## Look at

- `crates/greenlift-core/src/procs/session.rs`: `pgrep_argv` and `session_in_argv`
  (the new test lives beside them).
- `crates/relais/src/programme/launch/record.rs`: t11's former caller of the probe.

## Answer looks like

The test either asserts the kill succeeded (with a message naming the id), or
documents why an ignored kill is safe there. The `session_in_argv` tests still pass
on this machine.
