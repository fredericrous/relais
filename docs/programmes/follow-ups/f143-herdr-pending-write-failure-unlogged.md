+++
type = "task"
mode = "afk"
status = "open"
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
