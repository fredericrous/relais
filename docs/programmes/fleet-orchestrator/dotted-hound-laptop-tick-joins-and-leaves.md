+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["zigzag-horse-homelab-runs-a-tick"]
repos = ["relais"]
+++
# The laptop tick joins when the laptop opens and leaves cleanly when it closes

## Question

With the homelab tick running (zigzag-horse), the laptop's `relais-tick-loop` becomes
a peer, as lanky-bay decides: on wake it reads the shared state, refreshes or gives
up its stale claims, and adds the Mac's free seats; on sleep its leases lapse
and the homelab tick takes its tickets over. Prove it across a real sleep.

## Look at

- lanky-bay's Resolution (points 2 and 3), zigzag-horse.
- `~/.local/bin/relais-tick-loop`, `relais programme watch`, the launch
  records.

## Answer looks like

A run log across one sleep and wake: no ticket started twice, no fold made
twice, the Mac's seats used while it was open, and a woken Mac session that
lost its lease stopped by the fence.
