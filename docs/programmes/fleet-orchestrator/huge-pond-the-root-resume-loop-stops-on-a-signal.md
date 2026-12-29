+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a signalled tick resumes no further root session, starts no relay or wait run and sweeps no herdr pane; the next tick takes the rest.

The root pass (`crates/greenlift/src/cli/programme/watch/roots.rs`, the path
after the rename) asks for a pending signal before each root resume and before
each relay or wait run. The resume under way finishes; a session not reached
keeps its ladder untouched and a relay spends no attempt. The herdr sweep after
the pass is skipped, and the tick's closing line says the next tick takes what
was not started. Only `programme tick` defers signals: a standalone
`programme watch` dies on one, as before.

Tests in `crates/greenlift/tests/programme_watch.rs`: a fake `herdr` signals
the tick between the first resume and the next start. Plan:
[root resume stops on signal](../../plans/2026-12-29-root-resume-stops-on-signal.md).
