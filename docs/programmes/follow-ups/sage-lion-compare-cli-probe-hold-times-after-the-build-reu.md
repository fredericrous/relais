+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2027-01-01"
+++
# compare cli-probe hold times after the build reuse

## Question

Compare a week of `cli-probe` hold times for relais worktrees in `waits.jsonl`
with the earlier medians (pearly-dusk, PR #1388). Report the share under 30 s,
the median and the p95. Before-count: 248 s first run (523 runs), 205 s later
runs (798 runs), 2026-12-25.

## Look at

`waits.jsonl`, `scripts/cli-probe-build.sh`.

## Answer looks like

A short table of the share under 30 s, the median and the p95, beside the
before-figures.
