+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The root resume loop stops on a signal

## Question

Filed from the leftovers of [t60](t60-pass-loads-the-map-once.md)'s session (PR #1434). The root resume loop in `watch/roots.rs` does not check for a signal
between resumes, so a Ctrl-C or SIGTERM during the loop still resumes the
remaining root sessions. Make it stop between resumes.

## Look at

- `crates/relais/src/cli/programme/watch/roots.rs`.

## Answer looks like

A merged change with a test: a signal after the first resume resumes no
further root session.
