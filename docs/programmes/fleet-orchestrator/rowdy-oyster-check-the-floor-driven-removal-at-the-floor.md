+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Check the floor-driven removal at the floor

## Question

Does the tick's floor-driven removal (t71) work the first time free space
drops to the floor? [pearly-star](pearly-star-count-disk-low-episodes-after-the-0-119-0-instal.md)
counted 0 `disk_low` events after the 0.119.0 install, but that came from
the room the manual reclaim freed (38.4 GiB free against a 15 GiB floor on
2026-12-27), so the removal itself was never exercised.

Filed by the pearly-star fold (leftover).

## Look at

- `~/.local/state/relais/orchestrator/reclaimed.jsonl`: the last line is the
  manual t71 run at 2026-12-23T20:14Z; wait for a later, tick-driven line.
- `~/.local/state/relais/orchestrator/events.jsonl`: `disk_low` events after
  that line.
- Free space against the 15 GiB floor.

## Answer looks like

Pass: `reclaimed.jsonl` gets a tick-driven line and no `disk_low` event
follows it. Otherwise, the dates of the failure and what the tick did. While
free space stays above the floor, report the free space and that the
question is still open.

## Resolution
