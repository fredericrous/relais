+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Signal paths of a drive pass have tests

## Question

Filed from the leftovers of [t60](t60-pass-loads-the-map-once.md)'s session (PR #1434). t60 made a Ctrl-C or SIGTERM end a pass's in-process git reads at once,
and these paths have no test:

- a `programme_drive` test that signals a tick while the watch's pause read
  hangs: a dead driver's claim survives and no root session is resumed;
- a signal during the pass's launches read, during map listing, and during
  the first load;
- `wait`'s `signalled_or`, and `Preview::Cut` on a signal.

## Look at

- `crates/relais/src/cli/programme/drive/in_process.rs`, the `programme_drive`
  and `programme_watch` test suites.

## Answer looks like

A merged change adding those tests, each red without the signal handling.
