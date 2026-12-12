+++
type = "task"
mode = "afk"
status = "open"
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
