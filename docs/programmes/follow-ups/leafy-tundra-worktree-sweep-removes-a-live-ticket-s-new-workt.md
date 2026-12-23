+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# worktree-sweep removes a live ticket's new worktree

## Question

Filed from t62's leftovers (PR #1283, 2026-12-23). The worktree-sweep skill
removes a ticket's worktree while its session is live and holds the claim,
when the branch has no commits yet: the sweep saw `HEAD on origin/main,
nothing else held` and removed the worktree of `relais-wt-t62`, which was
still empty. The sweep's idle guard (`MIN_IDLE_HOURS`) does not cover a
worktree that was just created with no commit. Should the sweep treat a
worktree with a live claim or a live session as held, whatever its commit
count? Read the sweep's held-checks before choosing.

## Look at

- `~/.claude/skills/worktree-sweep/sweep.py`, outside any repository: the
  held-checks and `MIN_IDLE_HOURS`.
- `relais programme claim` and its live-claim record, which the sweep must
  read.
- f107 (the idle guard on closed `prog/*` worktrees) for the shape of an
  earlier sweep change.

## Answer looks like

A sweep change that holds any worktree with a live claim or live session,
with a test for a fresh empty worktree under a live claim; or a recorded
no-change reason.
