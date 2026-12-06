+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t10-headless-driver-keeps-driving"]
repos = ["relais"]
+++
# A headless driver hands its drive line to a fresh session

## Question

A headless driver chains its launch reports inside one `claude -p` process
(t10). At its 200k bound it stops its waits, opts out of the watcher's
resume and ends with ``resume <repo> <slug> drive: <ids>``. What reads that
line from its `--output-format json` result and starts a fresh
`claude -p --session-id <new>` on it, without the clear-relay, and with
the driver lease (t17) passed on?

## Look at

- t10's Resolution and `/tmp/t10-probe` (if still there);
  `crates/relais/src/programme/launch/claude_code.rs` (`resume_detached`,
  the result file); the clear-relay's drive-line parser in greenbelay.

## Answer looks like

A merged change and a live proof on a scratch programme: a headless driver
told to clear at a tiny bound ends, and a fresh session adopts its running
launch within a minute.
