+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a Ctrl-C during a drive with a hung origin read exits promptly and leaves no git process

## Question

No one has yet pressed Ctrl-C during a drive while an origin read hangs. Confirm that the
drive exits promptly and leaves no `git` process behind. A machine can do this: run the
drive against a fake `git` that hangs on a checkout, send SIGINT to the drive, then check
its exit time and that no child `git` process remains.

## Look at

- The integration test's fake `git` for origin reads in greenlift.
- `crates/greenlift-programme/src/programme/load/origins.rs`: the reads and their child
  processes.

## Answer looks like

A recorded run, or a test, showing the drive exits within a few seconds of SIGINT and no
`git` child survives, with the result in the Resolution.
