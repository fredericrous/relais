---
status: done
branch: prog/fleet-orchestrator/t63-reap-owned-by-single-owner
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t63-reap-owned-by-single-owner
plan-id: p-01MAK09NT3942BA81BMCG5QCM5
---
# Reap owned_by has one owner

## Review panel
👉 **Decide:** none — approve if one iterator, `owned_by`, is the only owner of the `prog/<slug>/` selection.
📍 relais · 2 phases · 1 PR · next: Phase 1. Panel: backend, rust, tui, unix (sonnet-5-5). ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** a missing-directory test; the grep names its files; the dry run needs a listed worktree.
**Verdicts:** round 1: 4 approve-with-changes; round 2: 4 approve; words 504 → 567 (×1.13); remove 0, merge 0.
📄 Full reviews: `docs/plans/2026-12-24-reap-owned-by-single-owner.reviews.md`

## Picture

```
today                               after this plan
-----                               ---------------
worktree list                       worktree list
  |--> reap       : owned_by          |
  |--> give_back  : own prefix        +--> owned_by --> (id, branch, tree)
  |--> measure    : own prefix               |--> reap, kept_unprobed
  |--> worktree_of: own full ref             |--> give_back, measure
  +--> lossless   : own prefix               |--> worktree_of
                                             +--> lossless select
```

A listed worktree used to be matched to its programme in five places; now
`owned_by` matches it once and each caller only filters on the ticket id.

## Goal
`owned_by` in `reap.rs` is the only code that decides which listed worktrees
belong to a programme (`prog/<slug>/<id>`, the primary checkout skipped).
`give_back.rs` and `lossless.rs` call it instead of copying it. Behaviour does
not change.

## Non-goals
- `is_fold` (lossless) classifies a branch name as a fold run; it lists no
  worktree and stays.
- Code that builds one ticket's branch name (`pushed`, `push.rs`) stays.
- The repeated `git worktree list` call and its error notes stay.
- No release note: nothing a user sees changes.

## Code review
- relais: backend, lang:rust (unix, tui left out: no output, flag or exit code changes)

## Behaviour
Unchanged. `owned_by(listed, slug)` becomes an iterator over
`(id, branch, worktree)`, in listing order, with the first (primary) entry
skipped; `branch` has no `refs/heads/`. The set of wanted ids leaves its
signature because the callers want different things from it:
- `reap`, `kept_unprobed`: the id is in the closed set;
- `give_back`: a candidate, whose path exists and holds a dependency directory;
- `measure`: in `ids`, and the path exists;
- `worktree_of`: equal to the one id, and the path exists;
- `lossless::select`: a candidate, or a fold branch while no event run lives.

## Phases
- [x] Phase 1 — `owned_by` yields the id and all six callers use it:
  `crates/greenlift-programme/src/programme/reap.rs`,
  `crates/greenlift-programme/src/programme/reap/give_back.rs`,
  `crates/greenlift-programme/src/programme/reap/lossless.rs` (its
  `branch_of`, left without a caller, is deleted). The existing
  tests are not edited; one unit test of `owned_by` is added in `reap.rs`
  (primary skipped, detached skipped, another slug and a slug that is a
  prefix of it skipped, listing order kept). One test is added in
  `reap/give_back.rs`: after a listed worktree's directory is removed,
  `measure` leaves its id out and `worktree_of` returns `None`.
- [x] Phase 2 — close the ticket with its Resolution:
  `docs/programmes/fleet-orchestrator/t63-reap-owned-by-single-owner.md`.

## Decision log
- 2026-12-24 — `measure` and `worktree_of` are included though the ticket
  names only the two files, because they hold the same selection and leaving
  them would keep two more owners. decided-by: agent (ADR-0080).
- 2026-12-24 — an iterator with the id, not a predicate argument, because
  `measure` returns ids and would otherwise strip the prefix again.

## Verification
- Phase 1: `cargo test -p greenlift-programme --lib reap` → the same tests
  pass as on the base, plus the two new ones → observed: base 65
  passed, branch 67 passed
- Phase 1: `cargo test -p relais --bin relais programme::reap` → passes → observed: 14
  passed
- Phase 1: in `crates/greenlift-programme/src/programme/`,
  `grep -n 'prog/{' reap.rs reap/give_back.rs reap/lossless.rs` → three lines:
  `owned_by`, `pushed`, `is_fold` → observed: `reap.rs:373`,
  `give_back.rs:466`, `lossless.rs:426`
- Phase 1: piloted run, `relais programme reap fleet-orchestrator --dry-run`
  with the base build and the new build, back to back from one repository root
  → same stdout, stderr and exit code, with at least one worktree listed (an
  empty report is recorded as not informative). It covers `reap` only; the
  other callers rest on their tests → observed: identical, exit 0, one worktree
  listed (t72 kept). The base was the installed 0.119.0, whose reap code has no
  diff with the base commit

- Full suite (relais run `run-66358ffa427c9-fffa`): one failure,
  `a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun`, the load
  flake already filed as follow-ups `nomad-lava`; rerun on this change,
  `programme_drive` → 43 passed. The failure stopped the suite, so the 14
  `relais` test targets after it were run apart → all passed. Clippy passed in
  the same run.

## Implementation review
- implementation-review (opus): approve, no findings; 98k, 31 s.
- backend (sonnet): approve, no findings; 58k, 27 s.
- lang:rust (sonnet): approve, no findings; 49k, 19 s.

## Outcome
`owned_by` is the only match of listed worktrees to a programme; six callers
filter what it yields. The ticket named two files; `give_back.rs` held three of
the copies.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=5e187427095f -->
