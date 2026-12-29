---
status: active
branch: prog/follow-ups/thin-pier-a-held-fold-run-resumes-its-own-open-pr
repos: [relais]
adrs: []
ticket: relais:follow-ups/thin-pier-a-held-fold-run-resumes-its-own-open-pr
plan-id: p-01MAZF8Z7V0MYWZ2QWT3N64QBD
---
# Held fold resumes PR

## Review panel

👉 **Decide:** none — approve if one fixed branch plus earlier answers is enough.
**Changed by review:** `<id>-fold` branch name; reuse and claim the worktree;
read older answers before opening a pull request.
**Verdicts:** 4 seats and Codex approve-with-changes; backend delta approve-with-changes.

## Picture

```
DONE of ticket t
  run 1: brief -> branch prog/<slug>/t-fold -> PR #7 -> HELD wait
  run 2: brief -> same branch + "the earlier run said ... PR #7"
         PR open   -> finish #7
         PR merged -> fold only what is missing
         PR closed -> same branch, or HELD person
```

Every run of one fold is sent to one branch, so to one pull request.

## Goal
A `done` event run that is run again (after `HELD wait`, or after a failed run)
finishes the pull request the earlier run opened, and opens no second one.

## Non-goals
- No model-free merge of a pending fold PR: the drive gets no forge client.
- No change to when or how often a fold is run again.
- `held`, `ended`, `finish` and `main_red` briefs keep their text.
- The stranded pass and its `finish` events are not changed.
- A `done` run's `HELD person` is not paged once its ticket is closed. That is
  older than this change (the brief already ends so) and is filed as a leftover.

## Code review
- relais: backend, lang:rust, unix (tui left out: no output change)

## Behaviour
- Every fold brief names one branch for the ticket, `prog/<slug>/<id>-fold` (the shape the worktree reaper reads as a fold),
  and tells the run to look for its pull request, in any state, before editing:
  open: bring it up to date, merge on green, open no other; merged: fold only
  what `origin/main` still lacks; closed unmerged: read why; `HELD person`
  naming the pull request when a person rejected it, else one new pull request
  from the same branch.
- To get the worktree, the run takes the one that already has the branch (`git
  worktree list`), else adds one on the local or `origin` branch, else creates the
  branch from `origin/main`. It keeps unpushed commits, never forces, and goes on
  only when `greenbelay owner claim` there exits 0 (else `HELD wait`).
- A run that follows another run of the same event also carries the end of the
  newest earlier run that answered (the previous one, then
  `earlier` newest first; a missing, partial or `is_error` result is skipped), as data, so a pull request on any other branch name
  (opened before this change) is taken up too. Include the selected answer's
  result-file path and the paths of older successful answers, newest first.
  When the selected answer is truncated or does not identify the fold PR, the
  brief requires reading those complete answers until its identity is recovered
  or the history is exhausted, before deciding whether to create a PR. These
  sources remain separate from the original ticket session's final answer.

## Phases
- [ ] Phase 1 — the fold brief (in its own `fold_task`, as `finish_task`) and the
  earlier answer, with tests:
  `crates/greenlift-programme/src/programme/drive/brief.rs`,
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift/src/cli/programme/drive/runs.rs`,
  `crates/greenlift/src/cli/programme/replay.rs`,
  `crates/greenlift/tests/programme_drive.rs`
- [ ] Phase 2 — docs, release note and ticket:
  `claude-plugin/skills/programme/SKILL.md`,
  `changes/fold-rerun-resumes-pr.md`,
  `docs/programmes/follow-ups/thin-pier-a-held-fold-run-resumes-its-own-open-pr.md`

## Decision log
- 2026-12-29 — a fixed branch per fold plus the earlier answer in the brief,
  because the branch survives a lost answer and the answer covers older branch
  names. A model-free merge on green was not taken: it needs a forge client for
  GitHub and Forgejo in the drive. decided-by: agent (ADR-0080)

- 2026-12-29 — the branch is `prog/<slug>/<id>-<session8>-fold`, not
  `<id>-fold`: ADR-0124 names a fold branch from the session, the event key is
  that session, and a later report of one ticket then gets its own branch.

## Verification
- Phase 1: a drive pass over a closed ticket's `DONE`, whose fold run answers
  `HELD wait: PR 7 pending`, then a pass past the backoff → the second run's
  brief names `prog/p/t1-fold` and holds the first answer; the first run's
  brief names the branch and holds no earlier answer → pending
- Phase 1: the brief names what to do for an open, a merged and a closed pull
  request, the claim and the existing worktree → pending
- Phase 1: run 1 answers `HELD wait: PR 7 pending`, run 2 ends `is_error` → the
  third brief holds run 1's answer and not the error text → pending
- Phase 1: run 1 names PR 7 on a legacy branch; run 2 successfully answers
  `HELD wait: branch owned` without a PR reference → the third brief retains
  access to run 1's complete answer and requires recovering the PR before
  creating another. Also cover a legacy reference outside the embedded tail,
  verifying the complete result-file path and recovery instruction → pending

## Full reviews (reference)

- backend (sonnet): approve-with-changes; branch shape, worktree and claim,
  newest answered run accepted. Delta: Codex finding resolved. Carried: the
  done brief needs its own place sentence and a main-checkout `HELD wait`.
  About 87k tokens, 96 s.
- lang:rust (sonnet): approve-with-changes; same worktree gap, `is_error`
  answers, three-run test, `fold_task` accepted. Carried: place sentence.
  About 94k tokens, 80 s.
- tui (sonnet): approve-with-changes; a held fold of a closed ticket is never
  paged. Older than this change; carried, filed as a leftover. 59k, 69 s.
- unix (sonnet): approve-with-changes; branch shape, leftover worktree, answer
  source accepted. Carried: main-checkout stop. About 65k tokens, 68 s.
- codex: approve-with-changes; high: a middle answer with no PR number lost the
  older ones (applied). Medium, carried: an unreadable or ambiguous PR lookup
  must end `HELD wait: fold PR lookup unresolved`, never count as absent.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=10e90b5d21c1 -->
