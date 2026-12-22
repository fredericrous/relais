+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the tick appends reap's report to `<state>/orchestrator/reap.log`, bounded at 256 KiB plus one `reap.log.1`.

Where: `log_reap` in `crates/relais/src/cli/programme/reap.rs`, called by the tick's hourly reap in `drive.rs`. Each pass writes `== <RFC 3339 time> reap --all (exit N)`, then one block per worktree (`removed <branch> <size>` or `kept <branch>: <gate>`, then its path) and the `reap: N removed (… freed), M kept` summary. An empty clean pass writes nothing; a reap that fails writes one `reap --all failed: <error>` line. At 256 KiB the file moves whole to `reap.log.1`. Read it with `tail -n 50 <state>/orchestrator/reap.log`. The launchd plist is unchanged (stdout stays /dev/null). Tests: `cargo test -p relais --bin relais log_tests`. A live launchd tick was not run. Plan: `docs/plans/2026-12-20-tick-writes-reap-report-to-log.md`.
