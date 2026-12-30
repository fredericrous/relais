---
status: done
branch: prog/fleet-orchestrator/happy-stork-work-programme-tickets-names-the-stderr-causes-a
repos: [relais]
adrs: [ADR-0099]
ticket: relais:fleet-orchestrator/happy-stork-work-programme-tickets-names-the-stderr-causes-a
plan-id: p-01MB2K6DYF6BHQQGGGY7PPJSS9
---
# Stranded stderr in the feature map

## Review panel

📍 relais · 1 phase · 504 words · next: Phase 1. Panel: backend (sonnet-5-6).
**Verdicts:** 1 approve; 0 carried; words 435 → 504 (×1.16); codex: approve-with-changes, 1 carried.
👉 **Decide:** none — approve if fixing the overlap here, not in cobalt-pagoda, is right.
**Changed by review:** repository-level causes; GitHub-only `gh pr view`; the drive lines are the `follow-ups` pass's.

## Picture

```
 a read fails in    ->  said on stderr as     ->  and followed by
 ------------------------------------------------------------------
 fetch, board, PR list  <repo>: <cause>           next: that command
 claim store            <repo>: <cause>           -
 checks (ci wait)       <repo> <branch>: <cause>  next: ci wait
 merge-after: PR        <repo> <branch>: <cause>  next: gh pr view (GitHub)
 a map (follow-ups)     follow-ups: <cause>       -
        code since PR #1645; no Rule yet -> three Rules
```

A failed read already names its cause and next command; after this plan the feature map says so too.

## Goal

`features/work-programme-tickets.md` states what the stranded pass prints on
stderr when a read fails, and its `next:` lines (code of PR #1645), so a review
of a later change to those lines has a Rule to check it against. `greencrag
check` exits 0.

## Non-goals

- Any change to product code or its messages.
- The five `after-malformed` warnings: the follow-ups ticket peachy-oak owns
  them, and a warning does not change the exit status.
- Running `greencrag` in CI (follow-ups ticket acid-bear).

## Code review

- relais: none — markdown only

## Behaviour

No program behaviour changes. In `features/work-programme-tickets.md`:

1. Three Rules, after the Rule on live or unknown owners' branches:
   - the causes the stranded pass says on stderr, `--quiet` or not: per
     repository, a map, fetch, board or PR list that failed; the claim
     store's error once per message; per branch, what `greengate ci wait` or
     `gh pr view` answered and a `merge-after:` that could not be read. The
     `shared state unread` line is the exception: `--quiet` drops it;
   - its `next:` lines: which command follows a failed fetch, board, `gh` or
     other read, a failed branch, a `ci wait` cause and a `merge-after:` cause
     looked up on GitHub (a Forgejo one gets no `next:` of its own);
   - the lines of the `follow-ups` drive pass when it cannot list the maps or
     read one: prefixed with its own slug, and none after a cut or a signal.
2. `greencrag check` exits 1 on main: `crates/greenlift-view/src/tui/` is owned
   by `watch-host-slots`, and `work-programme-tickets` lists its parent. The
   parent entry becomes `crates/greenlift-view/src/*.rs`, which covers the files
   beside `tui/` (`cells.rs`, `lib.rs`, `load.rs`, `model.rs`, `run.rs`) and any
   added later. Tried: its `*` stops at `/`, and the check exits 0. `watch-host-slots` stays the one owner of
   `tui/`, and its Notes already say the shell is shared.

## Phases

- [x] Phase 1 — the Rules and the split entry: `features/work-programme-tickets.md`

## Decision log

- 2026-12-30 — the overlap is fixed here, though the follow-ups ticket
  cobalt-pagoda names it, because this ticket's answer needs exit 0.

## Verification

- `greencrag check` → exit 0, no error; the same five warnings.
- `greencrag for` on each file of `crates/greenlift-view/src/` → one owner each:
  `watch-host-slots` for `tui/`, `work-programme-tickets` for the rest.
- Each clause of the Rules against the code and the tests of PR #1645
  (`programme_stranded`, the unit tests of `stranded/repository.rs` and
  `drive/intake.rs`) → each clause holds, and the tests pass.

## Verification results

Observed on 2026-12-30.

- `greencrag check` on the final text: `0 errors, 5 warnings, 0 info`, exit 0; on main before: 2 errors, 5 warnings, exit 1.
- `greencrag for` on the nine files: `work-programme-tickets` alone owns the five beside `tui/`, `watch-host-slots` alone the four in it.
- `cargo test -p greenlift --test programme_stranded`: 10 passed, `a_ci_wait_still_pending_says_why_at_exit_11_and_nothing_at_75` among them; the binary's `programme::stranded` and `programme::drive::intake` tests: 38 passed, 0 failed.
- Clauses no test asserts, read in the code: a branch's `next:` (`look_at`), a lost event's dry run, and what `--quiet` drops.

## Implementation review

- Round 1: approve-with-changes (4), Rule findings fixed; 114k, 46 s.
- Delta: approve-with-changes, 1 new low (too broad on `--quiet`), fixed; 33k, 22 s.
- Confirming Delta: approve-with-changes; only this closing commit was left; 25k, 18 s.

## Outcome

Three Rules state the causes, the `next:` lines and the `follow-ups` pass's map
lines, and `greencrag check` exits 0. The follow-ups ticket cobalt-pagoda asks
for the same overlap fix, so it can close on this change.

## Full reviews (reference)

- Round 1, backend (sonnet): approve-with-changes, 4 findings, all applied; 66k, 62 s.
- Round 2, backend (sonnet): approve, all resolved; 32k, 22 s.
- Codex: approve-with-changes; 1 medium (`ci wait` exits 11 and 75) carried into implementation.

<!-- panel: repos=relais adds= reviewers=backend body-sha=fc5855b86334 -->
