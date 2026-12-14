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

gist: `take_pending` renames the queue to `herdr-pending.taking.<time>.<pid>` before reading it, so an entry appended meanwhile lands in a fresh queue file for the next take.

Rename, not a lock: an append must never block or fail a launch for a viewer. A `.taking.*` file left by a crash is read with the next take, and one that cannot be read is kept. Accepted window: an append that opened the file before the rename and writes after the read (one `writeln`). Tests: `an_entry_appended_after_the_claim_survives_for_the_next_take`, `a_file_a_crashed_take_left_is_read_with_the_queue`. Plan: `docs/plans/2026-12-14-herdr-take-pending-rename.md`.
