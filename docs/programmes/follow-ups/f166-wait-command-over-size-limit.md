+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `wait_command` is over the size gate's function limit

## Question

Filed from f127's final answer. The pre-commit `greenspotter-size` check
warns that `wait_command` in `crates/relais/src/cli/programme/launches.rs` is
108 lines (limit 100). The check is warn-only and f127's PR did not waive it.
Should the function be split, and where does the cut fall?

## Look at

- `cli/programme/launches.rs`: `wait_command` (around line 382) and the
  unchecked-report warning gated on `ExitRead::is_unchecked`.

## Answer looks like

`wait_command` is at most 100 lines, split along a seam its tests already
exercise, with no change to what `wait` prints; or a waiver with a reason, if
no split reads better.

## Resolution

gist: split `wait_command` at the ended-session read; it is now 99 lines.

The post-loop match moved into `ended_session`; `wait` prints the same.
