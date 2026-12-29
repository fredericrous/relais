---
status: done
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
  run 1: brief -> branch prog/<slug>/t-s8-fold -> PR #7 -> HELD wait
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
- Every fold brief names one branch for the ticket, `prog/<slug>/<id>-<session8>-fold` (a shape the worktree reaper reads as a fold),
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
- [x] Phase 1 — the fold brief (in its own `fold_task`, as `finish_task`) and the
  earlier answer, with tests:
  `crates/greenlift-programme/src/programme/drive/brief.rs`,
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift/src/cli/programme/drive/runs.rs`,
  `crates/greenlift/src/cli/programme/replay.rs`,
  `crates/greenlift/tests/programme_drive.rs`
- [x] Phase 2 — docs, release note and ticket:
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
The model is a stub in every drive test: they check what a run is told, on the
real binary, not what a model then does.
- Phase 1: fold run answers `HELD wait: PR 7 pending`, pass past the backoff →
  second brief names the same branch and holds that answer, first holds none →
  as expected (`a_fold_run_again_is_sent_to_its_branch_with_the_earlier_answer`)
- Phase 1: done brief names open, merged, closed, lookup unresolved, claim,
  worktree and main-checkout stop, no "worktree of your own from origin/main" →
  as expected (`a_done_brief_takes_up_the_pr_and_worktree_of_its_one_branch`)
- Phase 1: run 2 ends `is_error` → third brief holds run 1's answer, not the
  error → as expected (`a_failed_fold_run_does_not_hide_the_answer_before_it`)
- Phase 1: run 2 answers without the PR; a reference outside the tail → third
  brief names run 1's result file and says to read it → as expected
  (`an_older_answer_stays_reachable_when_a_newer_one_names_no_pr`,
  `a_done_brief_points_to_every_earlier_answer_a_pr_may_be_named_in`)
- Phase 1: a session-named fold worktree while its ticket is claimed → kept
  (`a_session_named_fold_is_kept_while_its_ticket_is_claimed`)
- `cargo test --no-fail-fast -p greenlift -p greenlift-programme` → one failure,
  `ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused`, in a
  file this branch does not touch; it passed alone.

## Implementation review
- implementation-review (opus): approve-with-changes; flag argument, three-run
  test, report-less answers, branch name, reaper guard fixed; plan closed here.
- backend, lang:rust, unix (sonnet): approve after two deltas; reaper ticket id
  fixed. deliberate: `answered()` compares a named problem string.
- deliberate: `start_run` stays over the size limit, as before this change.
  About 150k tokens at most per reviewer, under 2 min a round.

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
