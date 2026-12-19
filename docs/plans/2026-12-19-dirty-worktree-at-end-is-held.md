---
status: active
branch: prog/follow-ups/f209-dirty-worktree-at-end-is-held
repos: [relais]
ticket: relais:follow-ups/f209-dirty-worktree-at-end-is-held
---
# A worktree left dirty at a session's end is held and paged

## Goal

When the drive reads an ended launch whose worktree holds uncommitted edits
that are not junk, hold the ticket (`HELD dirty worktree <path>: <n> files`),
append `ticket_held` so the notifier pages the person once, and keep the
worktree. Edits that are only junk are cleaned and the worktree goes to f207's
removal.

## Steps

1. `reap.rs`: `junk_path` (root `AGENTS.md`/`CLAUDE.md`, any `.venv` or
   `__pycache__` component, `.watchman-cookie-*`) and `work_lines`, the
   non-junk `git status` count; `local_gates` uses it. New `Verdict::Dirty(n)`.
2. `lossless.rs`: for a ticket in `ended`, a non-junk count above 0 returns
   `Dirty(n)` before any other gate; `drop_generated` deletes all junk.
3. `drive.rs`: `hold_dirty` appends `ticket_held` with a `reason`, once per
   session (marker under the programme's run dir), and counts it as held.
4. `notify.rs`: a `ticket_held` with a `reason` pages that text.
5. Tests: junk-only ended tree removed; modified tracked file is `Dirty`, kept,
   and an unended ticket stays an ordinary keep.

The wider junk set applies only to the lossless pass (`common_gates_skipping`);
the plain reap and give-back passes keep ignoring just the generated agent
files, since they never delete junk. The dirty check runs before the other
gates on purpose: edits in a tree that is also in use or opted out are still
real work to page.

## Verification

- `cargo test -p greenlift-programme reap` (includes lossless): 64 passed.
- `cargo test -p greenlift-programme notify`: 17 passed.
