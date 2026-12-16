+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["f207-drive-removes-ended-worktrees"]
repos = ["relais"]
+++
# A worktree left dirty at a session's end is held and paged

## Question

On 2026-12-16, 17 worktrees with no live session held uncommitted edits.
Some were junk (`.venv`, `__pycache__`, untracked generated guidance), and
some were real work: half-done code in `duro-app`, `greenrack`, `amont` and
`relais` (`/tmp/wt-f139`), and staged plan and ticket edits in `decisions`
and `greenrack`. Nobody was told. They sat until a disk sweep found them.

When the drive reads an ended launch or event run whose worktree has
uncommitted edits, and those edits are not junk, should it record the ticket
as held (`HELD dirty worktree <path>: <n> files`), append `ticket_held` to
`events.jsonl` so the notifier pages the person, and keep the worktree? And
which untracked junk should it clear first: the f206 set, plus `.venv`,
`__pycache__` and watchman cookies?

## Look at

- `ticket_held` in `orchestrator/events.jsonl` and the notifier that reads
  it.
- f207's launch-end step.
- The 17 dirty worktrees on 2026-12-16 (`/tmp/wtclean/reduce.log` on the
  host, while it lasts): which edits were junk and which were work.

## Answer looks like

- A Resolution listing the junk set and the hold's wording.
- A test: an ended launch whose worktree has only `__pycache__` and an
  untracked `AGENTS.md` is cleaned and handed to f207's removal; one with a
  modified tracked file is held, paged once, and kept.

## Resolution
