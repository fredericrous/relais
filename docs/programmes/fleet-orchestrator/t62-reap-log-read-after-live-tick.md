+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# reap.log is read after a live tick

## Question

Filed by the fold of [t49](t49-tick-writes-reap-report-to-log.md), whose
Resolution says a live launchd tick was not run. Once the installed relais
holds PR #1240 and the orchestrator's hourly reap has run, does
`<state>/orchestrator/reap.log` exist with a `== <time> reap --all (exit N)`
header, and does each kept worktree show its gate? If any of t44's three
kept worktrees are still present, which gate kept them?

## Look at

- `relais --version` against the release that carries PR #1240.
- `tail -n 50 <state>/orchestrator/reap.log`.
- `log_reap` in `crates/relais/src/cli/programme/reap.rs`.

## Answer looks like

A Resolution quoting the log's last pass, or a filed defect when the log
is absent after a reap ran.
