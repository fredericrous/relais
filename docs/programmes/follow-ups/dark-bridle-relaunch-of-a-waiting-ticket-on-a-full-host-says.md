+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Relaunch of a waiting ticket on a full host says no place first

## Question

The implementation review of docile-stork (PR #1466) carried this finding
unfixed: on a full host, relaunching a ticket that waits on an outside
release reports that there is no place first, before it names the wait.
The wait is the reason the ticket cannot run, so it should be named first.

## Look at

- The relaunch refusal path in the programme CLI, where the `waits_on`
  check (exit 8) sits beside the host-place check.
- The relaunch tests for a full host and for an unmet wait.

## Answer looks like

On a full host, relaunching a ticket whose wait is unmet names the wait
(with its `next:` refresh hint) before the no-place message, and a test
asserts that order.
