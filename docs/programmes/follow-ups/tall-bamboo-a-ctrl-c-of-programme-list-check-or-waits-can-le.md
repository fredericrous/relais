+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a Ctrl-C of programme list, check or waits can leave a ref lock

## Question

Filed by the fold of fleet-orchestrator
[curly-yarn](../fleet-orchestrator/curly-yarn-a-signal-during-the-board-fetch-s-ref-writes-lea.md)
(greenlift PR #1941), from the limit named in its final answer. The
programme load's `git fetch` now removes the ref locks a SIGINT or SIGTERM
leaves, but that sweep runs only when greenlift outlives its `git`.
`programme list`, `check`, `waits` and the other views do not defer signals,
so a Ctrl-C there ends greenlift together with git and can still leave a
0-byte `refs/remotes/origin/<branch>.lock`, which fails the next fetch. The
curly-yarn plan kept this out of scope. Does a Ctrl-C of a view during the
load fetch's ref writes leave a lock? If it does, make the views outlive
their fetch long enough to sweep, or clear the lock on the next load.

## Look at

- `crates/greenlift-programme/src/programme/load/fetch.rs` and its signal
  sweep, added by curly-yarn.
- How `programme drive` defers signals (`interrupt::reading()`), and which
  views do not.
- `features/stop-a-running-command.md`.
- The open [gifted-pocket](gifted-pocket-ctrl-c-on-programme-list-leaves-no-git-behind.md)
  (whether `git` outlives a Ctrl-C of `list`), which is a related but
  different question.

## Answer looks like

A test signals `programme list` (or another view) through the binary during
the load fetch's ref writes, and the next fetch succeeds with no `*.lock`
left under `.git`; or the view names the lock path it could not clear.
