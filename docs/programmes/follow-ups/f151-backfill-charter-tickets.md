+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Backfill charter_tickets on the approved maps

## Question

f117 added the `charter_tickets` key and the drive tripwire. An older relais reads a map with the key as invalid, so no map got it. Once the binary with f117 is installed and released, write the key on the two approved maps, from the ticket-file count at their approval commit.

## Look at

- `docs/programmes/fleet-orchestrator/map.md`: approved at 56e209984, 25 ticket files then, 34 on origin/main on 2026-12-13.
- `docs/programmes/relais-modularise/map.md`: approved at 32f40a243, 23 then, 31 now.
- `relais --version` on the machine that runs the tick, against the release carrying f117.

## Answer looks like

Each map's front matter gains `charter_tickets = <count at approval>` (25 and 23), `relais programme check` exits 0 on both, and a `relais programme drive --dry-run` on each reports no tripwire (34 and 31 are under 50 and 46).
