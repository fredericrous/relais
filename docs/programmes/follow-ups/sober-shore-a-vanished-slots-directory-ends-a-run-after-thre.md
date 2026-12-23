+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A vanished slots directory ends a run after three ENOENT polls

## Question

`admission_queue_unreadable` ends a run after 3 ENOENT polls when `/tmp/greenharness-slots-<uid>` vanishes between polls (`heavy.rs:1833`; greenharness-slots `lib.rs:861/1813/1939`). Failing closed is right, but on `PollFailed` NotFound the run could re-join the line via `acquire` at the remaining budget, or recreate the layout with `safe_dir`, extending `heavy/tests.rs:2185`. Re-joining loses queue position: a fairness call for the person. Runs 662f1447d6077-11877 and 662f143fe68ac-108eb were blocked at 00:13:35Z; who removed the directory is unknown.

## Look at

- `crates/greenlift-verify/src/verify/heavy.rs` (`admission_queue_unreadable`) and `heavy/tests.rs`
- The greenharness-slots crate `lib.rs` at the lines named

## Answer looks like

A recommendation on re-joining or recreating, a decision on fairness, and a test.

## Done when

- The fairness question is put to the person with options.
- A test covers the vanished directory.
