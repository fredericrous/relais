+++
type = "task"
mode = "afk"
status = "closed"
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

gist: the pass removes an ended launch's worktree in the pass that reads its end, and a fold run's worktree once no event run lives, both under the f206 gates.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f207-drive-removes-ended-worktrees.md

When each kind goes:

- **Ticket launch end** (`DONE`, `HELD`, no report): in the same pass. The
  transcript and HEAD-age gates are waived for a ticket the pass read as ended
  (its own session wrote them); clean, no process inside, not locked, and HEAD
  on `origin/<its own branch>` after the fetch still hold. A worktree with a
  process inside is kept and logged.
- **Event run end**: the programme's fold worktrees
  (`prog/<slug>/<id>-fold`, `-fold-<n>`) are candidates once no event run of
  the programme has a live process, with the same gates, the idle guards
  waived, and the pushed gate also met by HEAD on `origin/<base>`.
- **Fold PR merge**: covered by the last point: a merged fold branch pruned
  from origin has HEAD on base, so the next pass removes it.

Each removal appends `worktree_removed` (`programme`, `branch`, `path`, `at`)
to `orchestrator/events.jsonl`; the pass output lists it as before.

Tests (`reap/lossless/tests.rs`): an ended ticket with a fresh HEAD is removed
while the same ticket not ended is kept; an ended one with a process inside or
an unpushed commit is kept; a pushed fold worktree is kept while an event run
lives and removed after; an unpushed fold worktree is kept.

Follow-ups for the fold:
- `docs/fold-*` branches carry no programme slug, so they stay for the hourly
  sweep: widen the candidate list.
- a test for the fold merged to base with its remote branch pruned (the code
  path exists, `on_base`); a squash-merged fold is not on base by sha and stays
  for the hourly sweep.
- a drive-level test that the pass appends `worktree_removed`, and one for a
  `Pending` event run counting as busy (`event_run_busy`).
