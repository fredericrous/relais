+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `sweep.py` holds a closed ticket's `prog/*` worktree for its idle guard

## Question

Filed from [t42](../fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk.md)'s Resolution. `sweep.py` (`~/.claude/skills/worktree-sweep/sweep.py`, outside any repository) keeps a worktree whose HEAD moved under 24 h ago (`MIN_IDLE_HOURS`), the guard against a worktree a task has just created. On 2026-12-12, 85 of the 136 held worktrees were held only by that guard: their branch was `prog/*`, their HEAD was on `origin/main` with a clean tree, and their ticket read closed. Should `sweep.py` skip `MIN_IDLE_HOURS` for a `prog/*` branch whose ticket reads closed and whose session has ended? The release gate for `v*` repositories stays as it is.

## Look at

- `~/.claude/skills/worktree-sweep/SKILL.md` and `sweep.py`: `MIN_IDLE_HOURS`, the content gate and the held reasons.
- [t42](../fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk.md)'s Resolution: `reap` already skips the idle guard at fold time for a closed ticket, so the two gates would differ.

## Answer looks like

A sweep run that removes a closed-ticket `prog/*` worktree whose HEAD moved under 24 h ago, and keeps one with a live session in it. The Resolution names the change to `sweep.py`, which is not in this repository.
