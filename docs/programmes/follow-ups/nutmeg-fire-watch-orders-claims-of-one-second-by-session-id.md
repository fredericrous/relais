+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# watch orders claims of one second by session id

## Question


heavy-denim (PR #1800) found the drive could read a ticket's older launch as its
newest when two launches fell in one second: launches were dated in whole
seconds and ties broken by a random session id. Launch records now carry
milliseconds. `crates/greenlift-programme/src/programme/watch.rs:168` still
picks the newest handed-off claim with `max_by_key(|&(from, claimed_at)|
(claimed_at, from))`, so two claims within one second are ordered by session id,
the same way launches used to be.

## Look at

- `crates/greenlift-programme/src/programme/watch.rs` around line 168.
- How PR #1800 ordered launches (plan
  `docs/plans/2026-12-31-newest-launch-within-one-second.md`).

## Answer looks like

A merged PR where `watch` picks the newest claim in the same order the drive
picks the newest launch, with a test forcing two claims into one second.
