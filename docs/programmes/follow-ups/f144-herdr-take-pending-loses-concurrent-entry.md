+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `take_pending` reads the herdr queue then deletes it, so an entry added in between is lost

## Question

Filed from f89 (#876), whose last review round flagged it. `take_pending` reads `<watch>/herdr-pending` and then deletes the file. An entry appended between the read and the delete, for example by a resume running during a tick, is lost and its launch never gets its pane. Should the read-and-clear hold a lock shared with the append (a `LockFile`), or rename the file before reading it?

## Look at

- `crates/relais/src/programme/herdr.rs`: `take_pending` and the pending-queue append.
- `crates/greenlift-core/src/procs.rs`: `LockFile`, the lock primitive other stores use.
- f89's Resolution.

## Answer looks like

A merged change in which an entry appended during `take_pending` survives, with a test that interleaves an append between the read and the clear; or a Resolution that says why the window is accepted.

## Resolution

gist: duplicate of f142, which stays open and carries the fix (`take_pending` claims the queue by rename before reading).

f142 has the same question and answer. Its branch `prog/follow-ups/f142-herdr-take-pending-loses-concurrent-entry` already holds the fix: `take_pending` claims the queue by renaming it before it reads, with the interleaving test. f142 is still open, so the drive keeps tracking that fix to its merge. Doing the change twice would only conflict at merge. No change here.
