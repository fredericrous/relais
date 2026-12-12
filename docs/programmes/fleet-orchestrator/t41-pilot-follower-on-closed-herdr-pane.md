+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Pilot the follower against a really closed herdr pane

## Question

[t39](t39-follower-stops-on-closed-stdout.md) ends `relais programme follow` at its first failed stdout write, quietly for `BrokenPipe` or `NotConnected` and with a stderr line and `OperationalFailure` for any other error. It was tested with a failing writer only; the `| head -n1` and `>/dev/full` pilots and a closed herdr pane were not run. Which error kind does a closed herdr pane give the follower's write, and does the follower exit 0 quietly on it?

## Look at

- [t39](t39-follower-stops-on-closed-stdout.md)'s Resolution and `crates/relais/src/cli/programme/follow.rs`.
- [t35](t35-herdr-viewer-panes.md)'s Resolution.

## Answer looks like

A pilot with its observed exit status and stderr: a follower in a herdr pane that is then closed, plus `| head -n1`. If the pane gives an error kind other than `BrokenPipe` or `NotConnected`, a merged change that treats it as a closed pane, with a test. Else a Resolution that records the pilot and changes nothing.
