---
status: active
branch: prog/follow-ups/f82-merge-commit-prog-branch-holds-ticket
repos: [relais]
adrs: []
ticket: relais:follow-ups/f82-merge-commit-prog-branch-holds-ticket
plan-id: p-01M9JQCAXW2RWEJWCTNPWSDQ00
---
# Merge-commit prog branch released

## Review panel

👉 **Decide:** none — approve if a tip on main but off its first-parent history is always a merged branch.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** refs pinned to commit ids for one listing (codex); test advances main after the merge; SPEC and changelog state the fast-forward limit.
**Verdicts:** 4 approve after round 2, codex approve-with-changes (1 high, applied); 5 carried; words 584 → 768 (×1.32, the high fix exempt); remove 0, merge 0.
📄 Full reviews: [2026-12-11-merge-commit-prog-branch-released.reviews.md](2026-12-11-merge-commit-prog-branch-released.reviews.md)

## Picture

```
origin/main (first-parent history, left to right)

  o-----o-----M-----o   <- origin/main
  ^      \   /
  |       c-'           c = prog/<slug>/D, merged by merge commit:
  |                         on main, off its first-parent history
  |                         -> merged, D is ready
  prog/<slug>/E             fresh claim, cut from main, no commit:
                            on the first-parent history
                            -> not merged, E stays in flight
```

The picture shows the two branches whose tip is already on origin/main: the one merged by a merge commit, which is released, and the fresh claim, which keeps its ticket.

## Goal

A `prog/<slug>/<id>` branch that was merged into origin's default branch by a merge commit no longer holds its open ticket: `relais programme frontier` lists the ticket as ready. A fresh claim's branch, cut from the default branch with no commit of its own, still holds it.

## Non-goals

- A branch merged by fast-forward: its tip is on the default branch's first-parent history, exactly like a fresh claim's, and git alone cannot tell the two apart. It keeps reading as a fresh claim. The SPEC "Standing" paragraph and the changelog entry state this and name the release command: `git push origin --delete prog/<slug>/<id>` (and `git branch -d` locally).
- Reading claims, worktrees or `gh` in `branch_tips`: a live claim already holds its ticket on its own (`standings` reads both), so the branch test stays git-only and offline.
- Deleting merged branches.

## Code review

- relais: backend, lang:rust (unix, tui left out: no command, flag, exit status or output text changes)

## Behaviour

`branch_tips` reads each ref's commit id with its name (`%(objectname)` in the existing `for-each-ref`) and resolves the base to a commit id once per listing; `branch_is_merged` takes those two ids and never resolves a ref name again, so a branch that moves during the listing cannot mix two tips. A base that does not resolve keeps every branch held.

`branch_is_merged` (`crates/relais/src/programme/load.rs`) gains a second case, for a ref with no commit ahead of the base (`base..ref` is empty):

- the ref's tip is the base's tip, or lies on the base's first-parent history: a fresh claim, cut from the default branch. Not merged; the ticket stays in flight.
- the ref's tip is an ancestor of the base but not on its first-parent history: its commits came in as the second parent of a merge commit. Merged; the ref holds nothing.

The test: `git log --first-parent --format=%P <ref>..<base>` lists the first-parent commits of the base that the ref does not reach. The walk stops at the first commit the ref reaches, so the first parent of the last line printed is the ref's tip exactly when the tip is on the first-parent history. No line (tip is the base's tip), a git failure, or an unreadable answer reads as not merged, as f77's case does.

The squash and rebase case of f77 (a ref ahead of the base whose merge changes nothing) is unchanged. The doc comment on `branch_is_merged` names both cases and its `holds-until:` marker narrows to fast-forward. The git call goes through `answered(...)`; the last line is read with `lines().last()` and `split_whitespace().next()`.

Cost: one more `git log` per ref with no commit ahead of the base, its output one line per first-parent commit the ref is behind, read whole. The pilot measures it on a ref 800 or more first-parent commits behind.

A known limit, accepted: a ticket branch cut from another branch's commit rather than from the default branch reads as merged once that other branch lands by merge commit. Its claim, not its branch, holds the ticket until its first commit.

## Phases

- [ ] Phase 1 — the first-parent case and its test: `crates/relais/src/programme/load.rs`, `crates/relais/tests/it/programme_cli.rs`, `changes/f82-merge-commit-prog-branch-released.md`, `docs/SPEC.md`, `docs/programmes/follow-ups/f82-merge-commit-prog-branch-holds-ticket.md`

## Verification

- `a_prog_branch_merged_by_merge_commit_holds_no_ticket` in `crates/relais/tests/it/programme_cli.rs`: a branch at main's tip holds its ticket (frontier `["B"]`); after main advances by an unrelated first-parent commit the branch, now behind, still holds it (`["B"]`); a branch with one commit, merged into main with `git merge --no-ff`, with no claim and no worktree, lists its ticket as ready (`["B", "D"]`); after main then advances by one more first-parent commit, that branch, still an ancestor behind the merge, keeps D ready.
- f77's test `a_prog_branch_whose_work_is_on_the_default_branch_holds_no_ticket` still passes.
- Piloted: `relais programme frontier docs/programmes/follow-ups` built from the branch, in a scratch clone holding a merge-commit-merged `prog/follow-ups/<id>` branch of an open ticket, lists that ticket; its output and exit status otherwise match the pre-change build.

## Decision log

- 2026-12-11 — git-only first-parent test rather than claims or `gh`, because a claim already holds its ticket by itself and `frontier` must answer offline.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=913c25ea819a -->
