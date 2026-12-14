+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A skipped launch whose herdr-pending entry cannot be written logs nothing

## Question

Filed from f89 (#876), whose last review round flagged it. A launch that the herdr skip stamp skips (or whose herdr call fails) is queued in `<watch>/herdr-pending`, and the watch log gets one line naming the ticket. When the queue file cannot be written (disk full, permissions), nothing is logged for that skip: the launch gets no pane later and the person has no line saying so. Should the write failure log a line naming the ticket and the error?

## Look at

- `crates/relais/src/programme/herdr.rs`: the pending-queue append (`<watch>/herdr-pending`) and its skip log line.
- f89's Resolution.

## Answer looks like

A merged change in which a failed queue write leaves a watch-log line naming the ticket, with a test that a queue file that cannot be written is logged; or a Resolution that says why it stays silent.

## Resolution

gist: a herdr-pending write that fails logs `herdr: could not queue; <ticket> gets no pane (<error>)`.

`queue_pending` now returns the error, and `open_pane_for` writes the line through `herdr::note_unqueued` for a skipped launch, a launch whose herdr call failed, and a queued entry that cannot be re-queued. The launch itself still never fails. If the watch log is unwritable too, nothing can be logged. Test: `a_queue_file_that_cannot_be_written_is_logged_with_its_ticket`. Plan: `docs/plans/2026-12-14-herdr-pending-write-failure-logged.md`.
