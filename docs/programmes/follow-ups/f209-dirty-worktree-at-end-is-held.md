+++
type = "task"
mode = "afk"
status = "closed"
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

gist: an ended launch's worktree with real edits is held (`HELD dirty worktree <path>: <n> files`), paged once through `ticket_held`, and kept; junk-only is cleaned and removed.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f209-dirty-worktree-at-end-is-held.md

Junk set (untracked only): the root `AGENTS.md` and `CLAUDE.md` (f206), any
`.venv` or `__pycache__` path, and `.watchman-cookie-*`. The pass deletes
them before the f207 removal. Anything else, tracked edits or other
untracked files, is work.

Hold: for a ticket the pass read as ended, `n` non-junk status lines makes
the lossless pass return `Dirty(n)`, keeps the worktree, and appends
`ticket_held` with `reason = "HELD dirty worktree <path>: <n> files"`, which
the notifier pages. A marker per session keeps it to one page.

Tests (`reap/lossless/tests.rs`): an ended tree with `__pycache__`, `.venv`,
a watchman cookie and an untracked `AGENTS.md` is removed; one with a
modified tracked file is `Dirty`, kept, and a not-ended one is an ordinary keep.

Follow-ups for the fold: a drive-level test of the once-only `ticket_held`
marker; fold-run worktrees are not held on dirt.
