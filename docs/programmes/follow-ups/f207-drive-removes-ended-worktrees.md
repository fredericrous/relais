+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["f206-lossless-worktree-removal-rule"]
repos = ["relais"]
+++
# The drive removes a worktree when it reads the launch's end

## Question

The drive pass already reads every ended launch and releases its claim. It
also starts event model runs (fold a `DONE`, judge a `HELD`), each in its own
worktree. Nothing removes those worktrees at that moment. On 2026-12-16, of
the 109 worktrees with no live session, 51 were ticket sessions that had
ended and 29 were fold or event-run worktrees under `/tmp`
(`prog/<slug>/<id>-fold`, `-fold-2`, `docs/fold-*`). A fold branch is not a
ticket id, so `reap` can never match it. One retried fold run made a second
worktree and a duplicate PR for the same closure (schema-studio #66 and #67
on 2026-12-14).

When the pass reads a launch's end (a `DONE`, a `HELD`, or a session that
ended with no report) and when an event run ends, should it apply the f206
rule to that worktree right then, instead of leaving it for an hourly sweep?
And for an event run, should the fold's worktree go once its PR merges or its
branch is pushed and clean?

## Look at

- The drive pass's launch-end step and the event-run worktree it creates
  (`crates/relais/src/cli/programme/drive.rs` and the event-run launcher).
- f206's rule and f200's answer for held tickets.
- `~/.local/state/relais/drive/*/runs/*.json`: which run made which
  worktree.

## Answer looks like

- A Resolution naming the moment each kind of worktree is removed: ticket
  launch end, event run end, fold PR merge.
- A test: a pass that reads a `DONE` whose branch is pushed and clean
  removes its worktree in the same pass; an event run's worktree is removed
  when the run ends with its branch pushed; a worktree with a process
  inside is kept and logged.
- The pass's output and `events.jsonl` say what it removed.

## Resolution
