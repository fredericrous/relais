+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "homelab"]
+++
# Why a ready ticket waited 22 hours in the agents-many-nodes drive

## Question

t10 found an-t20 with no blockers unclaimed from 2026-11-24 19:30 to 2026-11-25 17:47, and an-t21's first two commits 19 hours apart, while slots may have been free. What held them: the driver's context rule, a wait for the person, a held ticket, slots at the cap, a dead agent, or a driver that was not running?

## Look at

- homelab `docs/programmes/agents-many-nodes/map.md` Handoff history (`git log -p` on it for 11-24 and 11-25) and the `drive-wave5-handoff` and `wave6` merges.
- The driver transcripts of that day under `~/.claude/projects/` for the homelab session, and `~/.local/state/greenbelay/clear-relay/` for arm, clear and submit times.
- `greengate slots` journal for 11-24 to 11-25 if it is kept (`docs/plans/2026-11-23-slot-journal-records-holders.md`).

## Answer looks like

A timeline of the 22 hours with one cause per stretch, and for each cause the ticket in this programme that removes it, or a new ticket.

## Resolution
