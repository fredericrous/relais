+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Record a cloned-back repository's first ticket

## Question

Which is the first ticket of `CLIProxyAPI` or `Cli-Proxy-API-Management-Center`
that starts after its clone back, and did it run? This is the observation
[t71](t71-repositories-cloned-on-demand.md) still lacks:
[pearly-star](pearly-star-count-disk-low-episodes-after-the-0-119-0-instal.md)
found none by 2026-12-27 (no event names either repository and no map lists
either in a ticket's `repos`; `Cli-Proxy-API-Management-Center` is still
removed).

Filed by the pearly-star fold (leftover).

## Look at

- `~/.local/state/relais/orchestrator/events.jsonl`: events naming either
  repository.
- `~/.local/state/relais/orchestrator/reclaimed.jsonl`: the clone-back lines.
- Programme maps whose tickets list either repository in `repos`.

## Answer looks like

One line added to t71's Resolution naming that ticket, its start time and
whether its session ran on the cloned checkout; or, while none has started,
the date checked and "none yet".

## Resolution

gist: none yet on 2026-12-27; no ticket of `CLIProxyAPI` or `Cli-Proxy-API-Management-Center` has started since the clone back.

- Checked 2026-12-27 at about 11:50Z: `git grep '^repos *=' origin/main -- docs/programmes` in each of the 19 checkouts under `~/Developer/Perso` with a map, with no match for either repository.
- `events.jsonl`: one line names `CLIProxyAPI`, a `ticket_held` of homelab-offload `t24-litellm-live-test` on 2026-12-13, whose title names the homelab CLIProxyAPI service. That line comes before the removal and is not a ticket of the repository.
- `reclaimed.jsonl`: only the 2026-12-23 `intent` and `done` lines of the two removals.
- `relais programme repos`: `CLIProxyAPI` present, `Cli-Proxy-API-Management-Center` removed.
- Recorded in [t71](t71-repositories-cloned-on-demand.md)'s Resolution.
