+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A hung herdr costs a tick one wait, not one per launch

## Question

t35 cuts each herdr call at 3 s and each launch's calls at 6 s together. When herdr hangs, every launch of a tick still waits 6 s. Add a skip stamp: after a herdr failure in a tick, the tick's later launches skip herdr and go ahead at once.

## Look at

- [t35](t35-herdr-viewer-panes.md)'s Resolution and `crates/relais/src/programme/herdr.rs`.

## Answer looks like

A merged change and a test: with a hung fake herdr, a tick that launches several tickets waits once, not once per launch.
