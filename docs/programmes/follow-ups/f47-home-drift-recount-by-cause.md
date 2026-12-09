+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-05"
+++
# Recount home drifts by cause after a week of v0.93.0

## Question

f08 found 0.5 home-drift rows per run, nearly all of them `.git/config`
and the plugin JSONs, but only one row carried a cause. Over the week of
`home_drift` rows from 2026-11-28 01:36 UTC (v0.93.0 installed), how many
are `unexplained`, `call` and `writer`, and how many runs show at least
one unexplained drift?

## Look at

`evidence` rows of kind `home_drift` in the ledger with `at` from
2026-11-28T01:36; each row's JSON `cause`; `runs.created_at` over the same
window for the denominator. f08's Resolution has the earlier counts.

## Answer looks like

Per cause, a count, and the runs with an unexplained drift out of all runs.
It holds if unexplained drifts show on few enough runs that one stands out.
Otherwise name the writer behind the most frequent unexplained path for a
known-writer entry.

## Resolution

gist: over the week 50 home drifts had a known writer, 9 were unexplained and none came from a worker call; 9 of 131 runs showed an unexplained drift, all on `~/.claude/settings.json`, 8 of them Claude Code's `/model` saving the default model: that is the writer to add.

2026-12-09. Window: 2026-11-28 01:36 UTC (v0.93.0 installed) to
2026-12-05 01:36 UTC. Source: `evidence` rows of kind `home_drift` in
`~/.local/state/relais/ledger.sqlite`, the `cause` in each row's JSON
file, and `runs.created_at` for the denominator.

| cause | rows | what |
|---|---|---|
| `writer` | 50 | 40 `claude code plugin refresh` (30 `known_marketplaces.json`, 10 `installed_plugins.json`), 10 `git branch tracking` (a repository's `.git/config`) |
| `unexplained` | 9 | all `~/.claude/settings.json`, modified; 5 with the worker calls read, 4 without |
| `call` | 0 | |

59 rows over 131 runs, 0.45 per run, as in f08 (0.5). 41 runs have at
least one drift, and 9 have an unexplained one: 6.9%, one run in 15.

**It does not hold.** One real edit sits among eight routine ones. For
each unexplained row, the window is the run's `created_at` to the row's
`at`; the writer was looked for in every session transcript under
`~/.claude/projects/`:

- 1 row (`run-661728923cffb-dd6e`, 11-30 00:05) is another session's
  edit: session `34a08323` rewrote the `PATH` in `settings.json` with a
  Python one-liner at 11-29 23:23:19, for the rustup shim order. That is
  the drift the warning exists for.
- 8 rows have no tool call writing the file in any transcript, and each
  has a `/model` command typed in another session inside its window
  (`Set model to … and saved as your default for new sessions`). Claude
  Code writes the top-level `model` key of `~/.claude/settings.json`
  when it saves that default.

From the end of the week to 2026-12-09 12:38 UTC: 62 more runs, 42 rows,
39 by a known writer and 3 unexplained, again all `settings.json` and
all with a `/model` in the window. For the last one the file's mtime
(12:32 UTC) is the second of the `/model` (12:32:39). Over the whole
period 37 `/model` commands were typed, and 12 of 193 runs show an
unexplained drift: 11 from `/model`, 1 from the edit above.

The attribution of the 11 is by time: the snapshot keeps a hash, not the
file, so no row shows that only `model` changed.

**The writer to add**: Claude Code's `/model`, as a known writer named
for the model default, which matches when `~/.claude/settings.json`
differs in its top-level `model` key alone (a reduced hash without that
key, as the plugin files have). On these counts it leaves 1 unexplained
run in 131 over the week and 1 in 193 to date, the edit by hand. Any
other change to the file stays unexplained, as it should: between
2026-12-07 and 12-09 `apiKeyHelper` and `env.ANTHROPIC_BASE_URL` also
left the file, outside any run's window.
