+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The tick writes reap's report to a log

## Question

Filed from [t44](t44-first-real-reap-run-frees.md)'s Resolution. The launchd job sends the tick's stdout to /dev/null, so reap's report (what it removed, what it kept and the gate) is lost, and t44 could not tell why a real pass kept three worktrees the dry run listed. Where should the tick write that report (for example `<state>/orchestrator/reap.log`, bounded in size), so a kept worktree's gate can be read after the fact?

## Look at

- `crates/relais/src/programme/reap.rs` and the tick's call to `reap --all`.
- The launchd job's `StandardOutPath` in `relais install --watcher`.

## Answer looks like

A merged change with a test, and a Resolution stating what the report or log now shows.
