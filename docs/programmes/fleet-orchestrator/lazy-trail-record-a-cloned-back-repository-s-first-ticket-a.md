+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Record a cloned-back repository's first ticket, again

## Question


Which is the first ticket of `CLIProxyAPI` or `Cli-Proxy-API-Management-Center`
that starts once a programme map lists either in a ticket's `repos`, and did
its session run on the cloned checkout? This is the observation
[t71](t71-repositories-cloned-on-demand.md) still lacks:
[dual-condor](dual-condor-record-a-cloned-back-repository-s-first-ticket.md)
found none on 2026-12-27.

Filed by the dual-condor fold (leftover).

## Look at

- Programme maps whose tickets list either repository in `repos` (run
  `git grep '^repos *=' origin/main -- docs/programmes` in each checkout
  under `~/Developer/Perso` with a map).
- `~/.local/state/relais/orchestrator/events.jsonl`: events naming either
  repository after 2026-12-27.
- `~/.local/state/relais/orchestrator/reclaimed.jsonl`.

## Answer looks like

One line added to t71's Resolution naming that ticket, its start time and
whether its session ran on the cloned checkout; or, while no map lists
either repository, the date checked and "none yet" (the ticket then stays
open).
