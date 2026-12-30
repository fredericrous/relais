+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Stranded pass re-finishes a branch whose patch landed

## Question

How should the stranded pass treat a branch with a merged PR when every one
of its commits is already on the base by patch, but the base has since
changed the same lines? Today it reads "commits beyond a merged PR"
(`MergedWithMore`), and the tick sends a `finish` event with nothing to do.

On 2026-12-26 the homelab follow-ups tick sent `finish` for
`prog/follow-ups/fold-t111` (head `82ad18f29`, Forgejo PR #2159). The PR was
merged on 2026-12-17 from `1b8501469`, a copy of the same commit on another
parent. The branch head was committed one second after the merge, so it is
not an ancestor of main. `git cherry origin/main 82ad18f29` prints `-`: the
patch is on main. The ticket it filed (homelab t117) was later closed there.

The same gap reaches a branch with no PR of its own. On 2026-12-26 the
fleet-orchestrator tick sent `finish` for the local branch
`prog/fleet-orchestrator/fold-lithe-statue` (head `bc607f536`). Its two
commits had been pushed as `docs/fold-lithe-statue-closure` (#1345, closed)
and landed rebased by #1352. `git cherry origin/main bc607f536` prints `-`
for both, and origin has no branch of the ticket's name. With no PR on
record under that name, the branch classed `NoPr`: the pass tried to open a
PR, GitHub refused it (`No commits between main and …`, `Head ref must be a
branch`), and the failure became a session.

## Look at

In `crates/greenlift-programme/src/programme/stranded`:

- `probe.rs` `in_base()` says yes for an ancestor, or when `git merge-tree`
  gives the base's own tree. Main later edited `map.md` and the t117 file, so
  the merge conflicts (exit 1) and `in_base` is `Some(false)`.
- `probe.rs` `missing_from()` already runs `git cherry`, but only
  `unpushed()` uses it.
- `stranded.rs` `table()`: with no open PR and a merged one, the branch falls
  to `MergedWithMore`, which needs a session; with no PR at all it falls to
  `NoPr`, whose step opens one.
- Forgejo's API gives the branch's current head as a merged PR's `head.sha`
  (`82ad18f29` here, while `refs/pull/2159/head` is `1b8501469`), so that
  field does not tell what was merged.
- [casual-mink](casual-mink-stranded-pass-re-finishes-a-closed-renumbered-br.md)
  is the same waste from another cause: the ticket status read at the head.

## Answer looks like

A branch with no open PR and no commit missing from the base by patch is
classed `InBase`, which is only reported, whether a PR of its name was
merged or none exists. A squash merge of
several commits, followed by edits to the same lines, is not caught by
`git cherry`; say whether that case is left to a session.

Acceptance: a probe test where the PR merged a rebased copy of the head's
commit and the base then changed the same lines classifies as `InBase`. The
same branch with one more commit that is not on the base still classes
`MergedWithMore`. A second test: the same landed copy on a branch with no PR
on record and no branch on origin classes `InBase`, not `NoPr`.

## Seen again, where `git cherry` does not help

On 2026-12-30 the follow-ups tick sent `finish` for `docs/fold-svelte-dingo`
(local head `5f7cbf6c87`, "unpushed commits, and origin's branch diverged").
PR #1716 had merged a rebased copy, `7d705ed95f`, at about that time. The two
commits add the same lines; only the context differs, because another
Handoff paragraph had landed in between. So `git cherry origin/main` prints
`+`, not `-`. `git merge-tree` merges cleanly but adds the `map.md` paragraph
a second time, so `in_base()` says no and rebasing the branch would duplicate
it. `greenbelay worktree finish` kept the worktree (owner claim; not merged).

The fix must cover this case too, or say why it is left to a session: a
local head whose only unpushed commit was rebased and merged, with a
neighbouring line added on the base.
