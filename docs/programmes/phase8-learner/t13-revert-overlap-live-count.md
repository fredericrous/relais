+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-01"
+++
# Count revert rows that overlap their own task's files

## Question

After t10's fix ships in a release and the plugin is reinstalled, how many
new `revert` rows in `router_reassess` share a file hash with their own
task's `files_json`?

## Look at

- The installed plugin version (it must include t10's commit). If it does
  not, re-date this ticket a week on and say why.
- `router_reassess` rows with `event = 'revert'` written after the
  reinstall, joined to `router_tasks` on session and task.
- The transcripts' Bash commands for the `git revert` rows that have no
  files.

## Answer looks like

Counted in three groups:
- rows from explicitly named paths that overlap their task;
- rows from a `.` or directory expansion, which overlap by construction;
- `git revert` rows with no files. Pair these with their commands to give
  the share whose lookup failed (expected under 10%).

Also run t02's miss query on task rows written after the reinstall (t11's
scoped hashes), without the memory-file stop list. Expected: 0 false
misses from out-of-repository paths (t02 found 45). If every new task row
with edits carries `files: []`, suspect the `env -u … git` spawn t11 added
(the first non-`git`/`relais` binary the hooks run) before anything else.

In that query, the correction leg joins on the correction row's own
`files_json` (t12: the files edited after the correction) for rows written
after the reinstall, and keeps t02's join on B's whole `files_json` only for
older rows, whose correction files are `[]`. Report how many new correction
rows carry files, and `Ledger::router_correction_charges` over them: rows
charged, and tasks in `corrections_charged_away`.

If too few rows exist yet, re-date the ticket instead. If the overlap is
still zero, name the shape that misses.

## Resolution

gist: of 14 revert rows written since the t10/t11/t12 hooks were installed, 3 overlap their task, 4 have no files, 7 name files the task never edited; memory-file false misses are 0.

Measured 2026-12-13 on a `.backup` of the live ledger. The plugin cache holds
0.96.0 from 2026-12-03T22:22Z; t10 (`c3af2427e`) and t11 (`a281a46d1`) ship
in v0.78.0 and t12 (`8fcb9562f`) in v0.80.0, so every plugin since then has
them (installed now: 0.107.0, reinstalled 2026-12-10). The cutoff is
`recorded_at >= 2026-12-03T22:30Z`; only 14 `revert` rows exist since.

**Revert rows (14), three groups**

- Explicit paths that overlap their own task: **3** (`f591fd3b` 12-04,
  `d629792f` 12-07, `ffb7bada` 12-13). Before t10: 0 of 93.
- `.`/directory expansion: **0** rows (none of the 14).
- Rows with `files_json = []`: **4** (`44c2d32c`, `98c75347`, `a0b7788b`,
  `338e0263`). Of the four, `44c2d32c` ran `git checkout -q -- .` (a `.` expansion with no task
files to expand); the commands of the other three were not isolated in the
transcripts. No row is a `git revert <sha>` with a failed lookup, so that
share is **not measurable yet** (0 live `git revert` rows).
- The other **7** rows carry files that do not overlap their task
  (`ec8ab606`, `33da11eb` x2, `20361a81`, `15263c97`, `85149a0f`,
  `ebead877`). Their commands were `git checkout [<rev>] -- <paths>` run in
  a linked worktree (`cd /tmp/wt-f97 && …`, `git -C`), several on files the
  session wrote with `python3`/`sed -i`/heredocs in Bash, not with Edit or
  Write. The hash is repo-scoped by common dir, so a linked worktree
  matches; the likely shape that misses is **a reverted file the task
  changed through Bash, which `files_json` never records** (inferred from
  the commands, not proven row by row).

So the overlap is no longer zero (3 of 14, and of the 10 rows with files,
3 overlap). The miss shape to fix, if wanted, is Bash-written files.

**t02 miss query, no stop list**: 0 false misses from out-of-repository
paths. The memory-index hash `1ed8db4facf41d44` appears in 0 task rows
since the cutoff (48 in the preceding weeks). Only 1 completed review
exploration task exists since (d4-5, drawn), with 0 measured (unlinked), so
the per-stratum figure is not yet testable; the evidence is the absence of
the memory hash. New main tasks with edits carry files: 229 of 682 have
non-empty `files_json` (113 since 12-10), so the `env -u … git` spawn is not
blanking them. The correction leg was joined on the correction row's own
`files_json` for new rows.

**Corrections**: 8 correction rows since the cutoff, **4 carry files** (9
older rows with files before it). Charges, replicated in SQL from
`router_correction_charges`'s rule (no CLI exposes it): **0 rows charged**,
**0 tasks** in `corrections_charged_away`; no `flag` rows. No candidate
task within the preceding 24 h shared a file hash with any of the 4.

Follow-up worth filing: `files_json` omits files written via Bash.
