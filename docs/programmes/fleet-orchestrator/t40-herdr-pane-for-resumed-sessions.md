+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Sessions the watcher resumes get a herdr pane

## Question

t35 opens a pane only for detached ticket launches. Sessions the watcher resumes (drivers, root sessions) get no pane, so the person cannot follow them. Decide whether they should, and if so open or reuse the pane by name when the watcher resumes one.

## Look at

- [t35](t35-herdr-viewer-panes.md)'s Resolution and `crates/relais/src/programme/herdr.rs`.

## Answer looks like

A merged change, or a Resolution that says why resumed sessions stay without a pane.
