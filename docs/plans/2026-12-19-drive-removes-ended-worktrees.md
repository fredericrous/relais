---
status: open
branch: prog/follow-ups/f207-drive-removes-ended-worktrees
repos: [relais]
ticket: relais:follow-ups/f207-drive-removes-ended-worktrees
---
# The drive removes a worktree when it reads the launch's end

## Goal

f206's lossless pass keeps a worktree until HEAD and the session transcripts
have been still for 30 minutes, so a worktree of a launch the pass has just
read as ended waits for a later pass, and a fold run's worktree
(`prog/<slug>/<id>-fold`, `-fold-2`) is never a candidate. The pass removes
both once removing them loses nothing, in the pass that reads the end.

## Design

`reap/lossless.rs`, `Request` gains:

- `ended`: ticket ids whose launch the pass read as ended (`DONE`, `HELD`, no
  report), each with its end time. For them the transcript and HEAD-age gates
  accept a write made at or before that end (plus a 2 minute grace): the
  session that wrote it is over. Every other gate stays (clean, no process
  inside, not locked, pushed to `origin/<own branch>`).
- `events_idle`: no event run of this programme has a live process. Only then
  are the programme's fold worktrees (`prog/<slug>/<x>-fold[-n]`) candidates;
  they are removable also when HEAD is on `origin/<base>` (the fold PR merged
  and its branch pruned).

`drive.rs` passes both, and appends one `worktree_removed` line per removal to
`orchestrator/events.jsonl` (`programme`, `branch`, `path`). The pass output
already lists each removal. `docs/fold-*` branches carry no programme slug, so
they stay for the hourly sweep (follow-up).

## Tests

On real temporary repositories: an ended ticket's clean pushed worktree is
removed in a pass whose transcript and HEAD are fresh; the same ticket not
ended is kept; an ended one with a process inside is kept; a fold worktree is
removed when events are idle and pushed, kept when an event run lives, and
removed when merged to base with its remote branch gone.
