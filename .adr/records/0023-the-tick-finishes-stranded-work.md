---
id: ADR-0023
status: accepted
decisions:
  - key: programme.stranded-work
    choice: a detached `relais programme stranded` pass, started by the tick at most every 10 minutes, finishes what a gone session left in every driven repository, one step per branch and pass - push unpushed commits, open a PR for a pushed branch, rerun only-cancelled checks once, rebase a green branch behind its base and land it on its own branch, merge (`greengate ship`) a green PR that holds its base and has a review on record or changes docs only - and holds with one page work it must not touch (uncommitted files, a `held:` line, several `merge-after:` PRs); red, conflicting, unreviewed or open-ticket work becomes one model run (t46's `ended` event at once for a ticket branch, a `finish` event otherwise) that the drive takes before it starts a new ticket; only an owner the board reads as gone is acted on, and the pass never commits another session's files, deletes a remote branch or closes a PR
    first: true
    reason: on 2026-12-24 relais alone held 6 green or nearly green PRs, about 40 pushed branches with no PR and 5 worktrees of unpushed commits from sessions that had ended, while the tick kept starting new tickets; the person asked that finishing this work go first
---
# 0023 — the tick finishes stranded work before it starts new work

## Context

A ticket session that ends leaves its work where it stopped: a green PR nobody merges, a pushed branch with no PR, commits on one disk. t46 turned only an open ticket's `prog/` branch, idle for 24 h, into a model run; hand sessions and folds were not seen, and a green PR needs no model at all.

decided-by: agent (ADR-0080). Plan: `docs/plans/2026-12-24-tick-finishes-stranded-work.md`.

## Decision

1. **Its own command, started detached.** The board read alone took over five minutes for every repository and a land runs push gates, so the pass cannot run inside a tick. A hand run needs `--yes`; `--dry-run` lists and writes nothing.
2. **Gone owners only.** The owner is read from `greenbelay board`; a live or unknown owner is listed and never acted on, and just before each step the pass asks again for a live claim, a process in the worktree and an unmoved head.
3. **A push is no proof of review.** Code merges only with a passing implementation review on record for its tree, or a rebase of such a head with the same patch id; anything else goes to a session.
4. **Bounded.** Per repository and pass: one land, five PRs opened, one merge. A failed step backs its head off an hour; a second failure needs a session.
5. **Model work goes first.** A `finish` run reserves an event-run place (ADR-0022), one per map at a time, inside the judgement caps; over the daily cap it waits and holds no launch.

## Consequences

- `events.jsonl` gains `stranded_pushed`, `stranded_pr_opened`, `stranded_merged`, `stranded_held` and `stranded_unread`; `orchestrator/stranded.json` keeps each branch's class.
- Branches the board has not seen in 14 days are not read.
- Rollback: stop the tick's start (`relais orchestrator stop`), revert the change; `stranded.json` can be deleted.
