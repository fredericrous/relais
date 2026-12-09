+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A resumed session's spend counts against the budget

## Question

A resumed root session's own spend is not counted in the daily budget, and neither is a resumed driver's. Recommendation: count both from the ledger, by session id, from the time of the resume.

## Look at

`t21-tick-watches-root-sessions.md` § Resolution, t28's Resolution and the budget's session list.

## Answer looks like

The day's spend includes what a resumed root or driver spent after its resume, with a test.

## Resolution

gist: The tick's day spend counts each root session or driver it resumed, from the ledger by session id, from the stamp's first resume today (`max(00:00 UTC, first_at)`); a resumed session is never estimated and is no sample for another's estimate.

Plan: `docs/plans/2026-12-09-count-resumed-session-spend.md`.

- Source: the resume stamps every resume writes before its spawn,
  `<state>/watch/resumed/<id>` (drivers) and `<state>/watch/roots/resumed/<id>`
  (roots), written in the last 2 days (the launch records' cutoff). Read in
  `cli/orchestrator/resumed.rs`; dotfiles, locks, non-UTF-8 names, a missing
  directory and a stamp gone before its read are skipped silently; a stamp
  that cannot be read or holds no valid time prints `relais: resume stamp
  <path> unread: …` and leaves the day's spend a lower bound.
- Ledger: `orchestration_spend_by_session_bounded` keeps a row when its `at`
  is at or after its own session's bound; `…_since` is that call with one
  bound for all.
- One row per session: a session that is also a launch or a tick model run
  keeps that group and counts from 00:00 (duplicates no longer count twice).
- Group `resume` (`budget::RESUME_GROUP`): imported like the others; an
  unknown one (failed import, unpriced row) keeps its recorded rows, adds no
  median and marks the spend incomplete, with `relais: session <id> (resume)
  not imported: …; recorded spend retained as a lower bound`. A transcript
  with no rows today adds 0, silently.
- Known limits: a session resumed yesterday and used again today counts from
  00:00, use the tick did not cause included; when a stamp's 24 h window
  rolls over, `first_at` moves to the new resume, so the earlier resumed
  process's spend today before it died is not counted.
- Live proof, 2026-12-09, scratch `RELAIS_STATE_DIR`, the worktree binary,
  `relais programme watch --all --end-dead` (the tick's budget step): a root
  stamp for a real session with `first_at` 06:40 UTC gave `spend.json`
  `spend_micros` 1481674, equal to the ledger's 24 rows at or after
  06:40 (101 rows, 5501365, from 06:30); `relais orchestrator start` printed
  `last spend USD 1.48 (complete: true …)`; a broken stamp gave one stderr
  line and `complete: false`; a stamp for a session with no transcript
  added 0 and no line.

