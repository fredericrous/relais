+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# stop-a-running-command wording: guarded-read and probe-group claims too broad

## Question

Two sentences in `features/stop-a-running-command.md` are slightly too broad,
from the review of greenlift PR #1809 (placid-bat). The guarded-read definition
reads as covering `stranded`'s own `git fetch`, board read and probes, which are
killed at once. "What a session probe started gets SIGTERM" holds only for
processes outside the probe's own process group. Narrow both sentences to what
the code does.

## Look at

- greenlift `features/stop-a-running-command.md`, the guarded-read definition
  and the session-probe sentence.
- greenlift `crates/greenlift-core/src/procs.rs`: the `reading()` guard and the
  probe's process group.

## Answer looks like

Both sentences match the code's behaviour, and the feature-map test still passes.
