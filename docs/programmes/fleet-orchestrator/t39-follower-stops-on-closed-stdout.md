+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The pane follower stops when its stdout closes

## Question

`relais programme follow` keeps running when its pane is closed or its stdout is gone. Make it exit when a write to stdout fails, so a closed pane leaves no follower behind.

## Look at

- [t35](t35-herdr-viewer-panes.md)'s Resolution and `crates/relais/src/programme/herdr.rs`.

## Answer looks like

A merged change and a test: a follower whose stdout is closed exits instead of polling the transcript.

## Resolution

gist: `relais programme follow` stops at its first failed stdout write, so a closed pane leaves no follower once its session next writes.

- `cli/programme/follow.rs`: `say` returns the write result; the loop is `pump`, which propagates it. A `BrokenPipe` or `NotConnected` error exits 0 quietly (no `mark_ended`: the pane is gone); any other write error prints `relais: follow stopped: <error>` on stderr and returns `OperationalFailure`.
- Tests: a closed writer ends `pump` at the header, at a transcript line inside the loop while the session runs, and at the end line; only a closed pipe is a quiet exit.
- Limit: a follower notices a closed stdout only at its next write, so an idle session lingers until its next transcript line. No heartbeat was added. A closed herdr pane was not piloted live; its error kind may differ from `BrokenPipe`, and then the follower still ends, with a stderr line.
