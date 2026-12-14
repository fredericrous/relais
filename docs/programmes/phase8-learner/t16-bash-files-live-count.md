+++
type = "task"
mode = "afk"
status = "open"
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
