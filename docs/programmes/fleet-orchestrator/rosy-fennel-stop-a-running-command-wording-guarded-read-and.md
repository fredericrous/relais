+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the feature file now says which `stranded` reads are guarded and what of a session probe gets SIGTERM.

Both Rules of `features/stop-a-running-command.md` are narrowed. A guarded read
is now the `git fetch` and `ls-remote` calls of `reap` and of `stranded` acting
on a branch, the merge-line and forge client reads, and the launch's catch-up.
The forge client's wait for a pull request's checks is not one.
`stranded`'s opening fetch, board read and its probes' own commands are killed
at once. A session probe and its process group are killed at once; on Linux and
macOS the rest of its session gets SIGTERM, and what still runs 500 ms after the
probe is stopped is killed. No code changed; `feature_map` passes (3 tests).
