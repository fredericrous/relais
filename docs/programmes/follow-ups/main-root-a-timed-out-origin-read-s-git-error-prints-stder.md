+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a timed-out origin read's git error prints stderr raw

## Question

`git_failed` in `crates/greenlift-programme/src/programme/load/git.rs` prints
git's stderr unescaped, possibly over several lines, and gives no next command
when an origin read itself timed out. Escape it (control characters, one line or
an indented tail) the way the drive line and the refused read now do, give it a
next command where the path can be copied, and add a test. It is close to
[stern-stork](stern-stork-origin-exit-failure-message-escapes-control-char.md)
(the exit-failure message's raw path) but a different message.

## Look at

- `crates/greenlift-programme/src/programme/load/git.rs` (`git_failed`)
- `shown_path` and `command_target` in `load/origins.rs`

## Answer looks like

A PR with a test where git's stderr holds a control character and a newline,
and the printed error shows them escaped and names a next command.

Filed by the fold of exact-radish (greenlift PR #1708) from its leftovers.
