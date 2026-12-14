+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a lock-missed poll (`waiting` 0) now re-announces the last real place instead of "place 0"; the wait tests stay green under f54's harness.

2026-12-15. `take` in `heavy.rs` tells the pane the last real `(position, behind)` when the waiter's poll returns the empty placeholder queue; a real queue counts the waiter itself (`waiting >= 1`), so `waiting == 0` marks the placeholder. Before any real place was read, nothing changes. f97's breakage did not recur: under its harness (6 `yes` burners, `xargs -P 4`, 16 runs of `verify::heavy`) 16 of 16 runs had every test green except `cargo_pins_the_host_slot_for_tests` (red by design, f48), and the f97 dispatching test was 16 of 16 ok. `cargo test -p greenlift-verify --lib -- verify::heavy` is green unloaded. Plan: docs/plans/2026-12-15-place-zero-on-lock-miss.md.
