---
status: open
branch: prog/follow-ups/f141-herdr-pending-write-failure-unlogged
repos: [relais]
ticket: relais:follow-ups/f141-herdr-pending-write-failure-unlogged
---
# A herdr-pending write that fails is logged

## Goal

A launch that herdr skips (or whose herdr call fails) is queued in
`<watch>/herdr-pending`. When that write fails (a full disk, a permission),
nothing was logged: the launch gets no pane and the person has no line saying
so. Decision: the failure logs one watch-log line naming the ticket and the
error, `herdr: could not queue; <ticket> gets no pane (<error>)`. The launch
still never fails for it.

## Approach

- `herdr.rs`: `queue_pending` returns `Result<(), String>` (the error text);
  new `note_unqueued(watch_dir, ticket, error, now)` appends the line, like
  `note_skipped`.
- `launch.rs` `open_pane_for`: the skip branch and the failed-open branch log
  `note_skipped` on success and `note_unqueued` on error. Re-queued entries
  of the drain loop log it too, naming their own pane.
- Test: a `herdr-pending` that is a directory cannot be written; a launch
  skipped by a stamp then leaves the `could not queue` line naming the ticket.

## Code review

- lang:rust
