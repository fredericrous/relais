+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-27"
+++
# Count disk_low episodes after the 0.119.0 install

## Question

Did the 0.119.0 reclaim (t71: clone on demand and removal under the floor)
stop the `disk_low` episodes? Count the `disk_low` episodes over the three
days after the install (2026-12-23 22:13 local, the first day of the window
is 2026-12-23 and the last is 2026-12-27) and compare with the before-count.
The result decides whether the floor-driven removal is working in practice.

Also record in t71's Resolution a later ticket of a cloned-back repository
running after its clone: `CLIProxyAPI` is the one cloned back, and a ticket
of it, or of any repository the removal took, that starts after the clone
is the observation t71 still lacks. The agent judges this, on request.

## Look at

- Before-count: 15 (2026-12-22)
- `~/.local/state/relais/orchestrator/events.jsonl`: count the `disk_low`
  events dated from 2026-12-23 22:13 local through 2026-12-27.
- `~/.local/state/relais/orchestrator/reclaimed.jsonl`: the removal ledger,
  for the `CLIProxyAPI` clone back.
- [t71](t71-repositories-cloned-on-demand.md) Resolution: the install time and
  the removed repositories.

## Answer looks like

A number of `disk_low` events after the install, set against the before-count
of 15, with the dates. Plus one line in t71's Resolution naming a later ticket
of `CLIProxyAPI` that ran after its clone, or stating none has yet.

