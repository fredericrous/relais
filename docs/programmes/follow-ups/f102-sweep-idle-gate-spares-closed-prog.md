+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the hand sweep's idle guard is already 30 min for every branch (`MIN_IDLE_MINUTES`, not 24 h), so no `prog/*` special case is needed; no closed-ticket worktree is held by the guard now.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f102-sweep-idle-gate-spares-closed-prog.md

- The premise is stale. `~/.claude/skills/worktree-sweep/sweep.py` already sets `MIN_IDLE_MINUTES = 30` (line 93), and its comment cites the same 2026-12-12 finding (24 h held 85 merged worktrees). `SKILL.md` line 88 says 30 min. The 24 h figure the ticket reads is the superseded value.
- The answer's two acceptance points hold in a dry run on 2026-12-12 (`sweep.py --json --repo relais`): `prog/follow-ups/f94`, `f95` and `f96` read `SWEEP`, with `HEAD on origin/main, nothing else held`; `prog/follow-ups/f100` and `f101` read `HOLD`, with `ticket claim live`, so a live session keeps its worktree.
- Edge left as it is: a `prog/*` branch whose HEAD moved under 30 min falls through to the PR gates and is kept until the next sweep after 30 min. Within the hourly tick that is one run of delay. The release gate for `v*` repositories is unchanged.
- No change to `sweep.py` or to `reap` is made here; `sweep.py` is outside this repository, so nothing is committed for it.
- Idle-gate count across all repositories, dry run on 2026-12-12 (`sweep.py --json`): 0 of 84 worktrees held by the idle guard, against 85 of 136 on the day the ticket was filed.
