+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Record how much the first real reap run freed

## Question

Filed from [t42](t42-tick-cleans-worktrees-and-guards-disk.md)'s Resolution, which promises that its first real run is recorded in a follow-up docs PR (plan phase 5). The hand sweep freed 4.1 GB on 2026-12-12, but `relais programme reap --all` has not yet run for real. Once the installed tick runs it (the person's install step in the map's Handoff), how much did the first real run free, and did it remove exactly what the dry run listed?

## Look at

- `crates/relais/src/programme/reap.rs`: the gates and what a removal writes.
- `relais programme reap --all --dry-run --json`, run first to fix the expected list.
- `<state>/orchestrator/sweep.log` and `removed.jsonl`: the removals the real run logged.

## Answer looks like

A Resolution that states the GiB freed by the first real `reap --all`, the removals the dry run predicted and the real run made, and any worktree the dry run listed that the real run kept, with its gate.

## Handoff

held: the first real `relais programme reap --all` cannot run until the person's install step in the map's Handoff is done (stop the orchestrator, `relais install --watcher --write`, start it, on a release that holds t42): the installed relais 0.112.0 does have `programme reap`; the installed job is the one still on the old tick. Once it is installed, relaunch the ticket.
