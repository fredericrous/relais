+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-28"
+++
# Count revert rows that still miss after Bash-written files are recorded

## Question

t15 records the files a task's Bash commands plainly write in `files_json`.
After the release carrying it and the plugin reinstall (`relais doctor`'s
`plugin` finding names the release), how many `revert` rows written since the
install name files the task never recorded, against t13's 7 of 14 (cutoff
2026-12-03T22:30Z)? The agent judges, on request. Also report: tasks that
reached the 64-path Bash cap, and revert rows whose file is an `mv` source or
was written by an interpreter (the known misses). The result sets how gate 4
reads t02's miss bound.

## Look at

- t13's Resolution (method: a `.backup` of the live ledger, `revert` rows
  with `recorded_at` since the install, their `files_json` against the task's).
- t15's Resolution (what is and is not recorded).

## Answer looks like

Counts of revert rows since the install: overlapping, no files, files the task
never recorded; each of the last split by command shape from the transcripts.
Open when the plugin is not yet reinstalled: say so and re-date.

## Resolution

gist: since the Bash-written-files rule was installed, 6 of 20 revert rows name files the task never recorded (t13: 7 of 14); 5 of the 6 were written by an interpreter or generator, none is a plain Bash write or an `mv` source.

Measured 2026-12-31 on a `.backup` of the live ledger. t15 ships in v0.112.0;
the earliest installed plugin carrying it that the plugin cache still shows
is 0.114.0, created 2026-12-16T21:24:49Z, the cutoff. No `revert` row was
recorded between 2026-12-15T00:00 and that time.

**Revert rows since the cutoff: 20**

| Group | Rows | t13 |
|---|---|---|
| share a file with their task | 8 | 3 of 14 |
| `files_json = []` | 6 | 4 of 14 |
| name files the task never recorded | 6 | 7 of 14 |

Of the 14 rows with files, 8 overlap. Some rows repeat one session and task.

**The 6 unrecorded, by command shape (transcripts)**

- Written by `python3`: `a3e5de91`, `e61e0801`, `1513c947`, `eb479363`.
- Written by a generator (`go run . --name …`): `2282e007`.
- Written by git itself (`git checkout origin/main -- <path>`, then back to
  `HEAD`): `0e8daf45`.
- `mv` source: 0. Plain redirection, `tee`, `sed -i`, `cp`: 0.

Two of the six (`a3e5de91`, `e61e0801`) ran `git checkout stash@{0} --
<paths>`, which puts stashed work back. They are recorded as reverts although
nothing was thrown away.

All six reverted hashes match the files their commands name, so none of the
six is a path resolved from a wrong directory.

**The 6 rows with no files**

- A `$var` path, skipped by design: 2 (`781214b9`, `e7ec60f5`).
- Relative paths, run while the shell was in another directory than the one
  the session started in: 3 (`1e923701` at 21:10, `bdb02cfe`, `4595493e`).
  `store.router.cwd` is set only at `session.start`
  (`claude-plugin/hooks/register.ts`), so these resolve against the wrong
  directory. Here the session started in a directory that is no repository,
  so nothing was hashed; inside a repository it would give a wrong hash
  instead. Inferred from the code and the transcripts' `cwd`, not replayed.
  `bashWrittenPaths` takes the same directory.
- Command not isolated: 1 (`1e923701` at 20:56).

**64-path Bash cap:** no task started since the cutoff holds 64 or more file
hashes (1817 tasks, 802 with files). This does not prove none reached the cap:
the cap counts paths, the ledger holds only the hashes of paths in a
repository.

**How gate 4 reads t02's miss bound:** not as a tight bound. The file
overlap cannot see a file written by an interpreter or generator or by git
itself, a `$var` path, a relative path resolved from the wrong directory, an
`mv` source or a Bash path past the 64 cap. Each makes the observed miss
count an undercount, so the upper bound can be too low. A stash restore
recorded as a revert can add a false miss. decided-by: agent (ADR-0080); reopen: set status = "open" in
docs/programmes/phase8-learner/t17-bash-files-live-count.md.

**Recipe:** `router_reassess` rows with `event = 'revert'` and `recorded_at`
at or after the cutoff, joined to `router_tasks` on session, task and agent;
`files_json` intersected. File hashes are `sha256(<git common dir> \0
<repo-relative path>)[:16]`. Commands are the session's Bash calls at the
row's `at`.
