+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: 0 `disk_low` events after the 0.119.0 install (2026-12-23 22:13 local through 2026-12-27 00:20 local), against the before-count of 15; the episodes stopped, but no reclaim ran after the install, so the gap is the one-off reclaim's headroom, not floor-driven removal at work.

- **Count**, read on 2026-12-27 at 00:20 local from
  `~/.local/state/relais/orchestrator/events.jsonl` (9,710 lines, last event
  2026-12-26T23:17Z): no `disk_low` event is dated after
  2026-12-23T21:13Z (22:13 local). The three days after the install
  (2026-12-23 22:13 to 2026-12-26 22:13 local) are complete, and the
  window's last day, 2026-12-27, has none so far. The last `disk_low` is
  2026-12-22T15:02:47Z (free 7.69 GB under a 16.1 GB floor).
- **Before**, the same log by UTC date: 4 on 12-13, 3 on 12-14, 2 on 12-15,
  4 on 12-16, 5 on 12-17, 4 on 12-19, 6 on 12-20, 6 on 12-21, 2 on 12-22
  (36 in all); 9 in the 72 h before the install, 14 in the 96 h before it.
  The ticket's before-count of 15 is kept as given; on every reading the
  drop to 0 holds.
- **The tick stayed alive:** 8,297 `map_merge` events and the other tick
  kinds (`worktree_budget`, `main_red`/`main_green`, `stranded_*`,
  `load_open`/`load_shut`) run through the window, so the silence is not a
  stopped watcher. The installed binary is now 0.125.0.
- **Why it stopped:** `reclaimed.jsonl` has no line after
  2026-12-23T20:14:56Z (the manual `reclaim --yes` t71 records), so neither
  the tick's `reclaim_for_tick` nor anything else removed a repository or
  freed a cache after the install. `df` on `/` reads 40,240,272 KiB free
  (38.4 GiB, 92 % used) against the 15 GiB floor. The 0 episodes follow from
  the 8.9 GiB the manual run freed plus what the fleet's own sweeps keep
  free; the floor-driven removal has not been exercised in practice, so this
  count neither confirms nor refutes it.
- **Cloned-back repository:** no ticket of `CLIProxyAPI` or of
  `Cli-Proxy-API-Management-Center` has run since the clone. No event names
  either (the one `CLIProxyAPI` match is homelab-offload t24's title, held
  on 2026-12-13); no programme map in the fleet's repositories lists either
  in a ticket's `repos` (decisions' proportional-ship t19 and follow-ups
  f293 mention `CLIProxyAPI` in their text only); `CLIProxyAPI`'s index was
  last written 2026-12-23 21:15 local, its one worktree is the checkout, and
  `repos.json` still has `Cli-Proxy-API-Management-Center` removed. Recorded
  as a line in t71's Resolution.

