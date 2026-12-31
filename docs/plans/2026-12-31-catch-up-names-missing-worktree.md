---
status: done
branch: prog/fleet-orchestrator/quaint-nugget-catch-up-failure-line-names-a-missing-worktree-d
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/quaint-nugget-catch-up-failure-line-names-a-missing-worktree-d
plan-id: p-01MB4W8KQCSTXHWZEV48HWS7ZZ
---
# Catch-up names a missing worktree

## Review panel

👉 **Decide:** none — approve if a hint that runs is worth one more branch on the failure line.
**Changed by review:** the reason says the directory is gone; the test's path is git's own spelling.
📍 relais · 1 phase · 1 release note · 369 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** 2 rounds; tui, codex approve; lang:rust, unix approve-with-changes; backend approves final; 1 carried; words 315 → 369 (×1.17).
📄 Full reviews: [reviews](2026-12-31-catch-up-names-missing-worktree.reviews.md). Carried: an unreadable directory is not called gone.

## Picture

```
 set_aside: detaching the worktree that holds the branch fails
   its directory stands  -> next: git -C <worktree> status (as today)
   its directory is gone -> next: git -C <repo> worktree list
```

The suggested command always runs from a directory that exists.

## Goal

When a launch cannot set a diverged ticket branch aside because the worktree
holding it was deleted but not pruned, the failure line's `next:` command runs.
Today it is `git -C <missing dir> status`, which cannot.

## Non-goals

- Pruning the worktree, or moving the branch: the launch still leaves both alone.
- The other failure lines: they already name the repository. Only the reason of the
  one for a branch that is only behind changes. A file standing at the worktree's
  path still reads `could not look at …`, with a `next:` that runs.

## Code review

- relais: backend, lang:rust (unix, tui left out: one existing stderr line changes its hint)

## Behaviour

In `Ticket::set_aside`, when a holder cannot be detached:

- nothing stands at its path (one that cannot be read is not called gone): the
  line ends
  `next: git -C <repo> worktree list`, which marks that worktree `prunable` (or
  `locked`, if it was locked);
- otherwise: `next: git -C <worktree> status`, as today.

In the first case the reason reads `its worktree's directory is gone` instead of
the spawn error; so does the line for a branch that is only behind. The rest of the line
(`could not detach <dir>, so <branch> is left unmoved …`),
the kept ref and the unmoved branch do not change.
`a_holder_whose_directory_is_gone_is_not_called_detached` asserts that reason.

## Phases

- [x] Phase 1 — the hint, its test, the release note and the ticket's Resolution:
  `crates/greenlift-programme/src/programme/launch/catch_up.rs`,
  `changes/catch-up-names-missing-worktree.md`,
  `docs/programmes/fleet-orchestrator/quaint-nugget-catch-up-failure-line-names-a-missing-worktree-d.md`

## Decision log

- 2026-12-31 — made by hand, not through a relais run: one expression and two
  assertions, which the relais skill says not to route. decided-by: agent (ADR-0080)
- 2026-12-31 — a directory that cannot be read (a permission error) keeps today's
  line: only a missing path, or one that is not a directory, is called gone
  (carried from unix, round 2). decided-by: agent (ADR-0080)
- 2026-12-31 — from the code review: a path under a file is gone too, and a branch
  only behind in a gone worktree names the same reason; its `next:` already ran.
  decided-by: agent (ADR-0080)

## Verification

- `a_holder_whose_directory_is_gone_is_not_called_detached` also asserts that the
  line ends with `next: git -C <repo> worktree list`, and that the same command
  run there prints `prunable`. It fails with the source change removed and passes
  with it.
- `a_refused_switch_leaves_the_branch_unmoved` also asserts
  `next: git -C <worktree> status`, so a standing worktree keeps its hint. The
  expected `<worktree>` is `shell_quote` of
  `git(&world.tree, &["rev-parse", "--show-toplevel"])`, because git reports the
  resolved path (`/private/tmp` on macOS, `C:/…` on Windows, where
  `std::fs::canonicalize` would give `\\?\C:\…`).
- `cargo test -p greenlift-programme catch_up`, clippy with `-D warnings`, `cargo fmt --check`.

Observed on 2026-12-31 (macOS):

- with the new branch disabled: 13 passed, 1 failed, the gone-directory test, on
  `spawn: No such file or directory (os error 2); next: git -C <missing dir> status`;
- with it: 14 passed; after the code review's fixes, 16 passed (two new tests);
  clippy and `cargo fmt --check` exit 0;
- Linux and Windows: not run here.

## Implementation review

- implementation-review: approve-with-changes on the delta, plan wording corrected; test for a gone path added (88k, 35 s; delta 29k).
- lang:rust: approve on the delta; `NotADirectory` counts as gone (47k, 23 s; delta 14k).
- backend: approve; a branch only behind names the same reason (53k, 18 s; delta 16k).

## Outcome

Shipped as planned, plus the reason on the behind-only line.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=b5db774b0c5e -->
