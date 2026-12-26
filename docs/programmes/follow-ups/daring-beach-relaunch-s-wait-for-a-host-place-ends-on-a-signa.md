+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relaunch's wait for a host place ends on a signal without a word

## Question


`relaunch`'s own wait for a host place ends on SIGINT or SIGTERM without a
word (`crates/relais/src/cli/programme/relaunch.rs:115`). It should print that
no session was started, and its retry command. Found by cool-heron's review.

## Look at

- `crates/relais/src/cli/programme/relaunch.rs:115`, the wait.
- cool-heron (PR #1412), which did the same for `launch`.

## Answer looks like

A signal in the wait prints that no session was started and the retry, with a
test.
