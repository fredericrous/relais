+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A poll that misses the host-slot admission lock tells the pane "place 0"

## Question

Filed from f97's Resolution and final answer (PR #926). When a poll cannot get the host-slot admission flock without blocking, the waiter returns an empty queue (position 0, no holders), and the wait announces that placeholder to the dispatching pane as "place 0". So the pane can be told a transient place 0 on a lock miss, before the real place 2 is read. f97 fixed the test to ignore such lines, and left production as it was: keeping the last real place on a lock miss broke two other wait tests under load.

Should the production wait hold the last real place on a lock miss, or otherwise stop announcing a placeholder, and how are those two wait tests made to pass under load?

## Look at

- `crates/greenlift-verify/src/verify/heavy/tests.rs`, `host_slots`: the test now ignores lines that name no holder (f97's Resolution).
- The greenharness slots crate's `Waiter::poll_with`, which returns `Queue::default()` on a lock miss (outside this repository).
- f97's Resolution: the breakage seen when the last real place was kept.
- [f54](f54-heavy-setup-slot-test-flake.md): the cause of the lock miss (a sibling's forked child holds the flock until it execs).

## Answer looks like

A Resolution that either stops the pane from receiving a placeholder 0 on a lock miss, with the two wait tests that broke green under f54's harness, or shows that the placeholder cannot be avoided without the same breakage and says where the decision lives.
