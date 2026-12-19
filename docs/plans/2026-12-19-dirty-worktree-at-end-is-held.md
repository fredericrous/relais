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

- `an_ended_tree_with_only_junk_is_cleaned_and_removed`: `__pycache__`, `.venv`,
  a watchman cookie and an untracked `AGENTS.md` on an ended, pushed tree;
  expected one removal and the path gone; seen: passes.
- `an_ended_tree_with_a_modified_tracked_file_is_dirty_and_kept`: a modified
  `a.txt` plus one stray untracked file; expected `Verdict::Dirty(2)`, a line
  starting `HELD dirty worktree`, the path kept, and an unended ticket an
  ordinary `dirty` keep; seen: passes.
- `a_dirty_worktree_hold_pages_its_reason_apart_from_the_model_run_hold`: a
  plain hold and one with a `reason`, same ticket and day; expected different
  page identities and the reason line in the text; seen: passes.
- Plain reap and give-back tests (`cargo test -p greenlift-programme reap`, 64
  in all) still pass: their dirt rule is unchanged.
- Not covered, filed as a fold follow-up: a drive-level test of the
  once-per-session `ticket_held` marker.
