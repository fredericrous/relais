+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A driver can relaunch a held ticket on a tick-driven map

## Question

On 2026-12-19 the person lifted the holds of four homelab agents-many-nodes
tickets (homelab PR 2264 rewrote each `held:` line on main): an-t151, an-t205,
an-t225, an-t229. None restarted. `relais programme drive` does not start a
ticket again once its newest launch ended held or in error; `relais programme
claim` refuses with "agents-many-nodes is driven by the tick; set `pause` in
map.md to drive by hand"; the programme skill says `claim` exits 8 on a paused
map; and `rearm` only resets given-up events. So no supported command
relaunches them. Give the driver one: rearm a held launch, or let a drive pass
start a ticket again once its held reason is gone from main.

## Look at

- `relais programme drive`, `claim`, `launch` and `rearm` (the held-launch
  check and the tick-driven refusal).
- The relais `programme` skill's Drive section, "a ticket held by its run
  stays held until someone launches it by hand".
- homelab PR 2264 and the agents-many-nodes map's Handoff of 2026-12-19.

## Answer looks like

A merged change where, on a tick-driven map, a ticket whose held line was
rewritten on main (or that a documented command re-arms) starts on the next
drive pass, with a test; and the skill text matches the command.

## Resolution

gist: `relais programme rearm <slug> --held --ticket <id>` releases a held or ended ticket; the next drive pass starts it.

The release is a `released` entry in the drive store (`events.json`). It
covers the launches that started before it: their held or ended rows no
longer pin the ticket. A parked ticket joins `ready` directly. A judgement
run still under way keeps the ticket out until that run ends. The pass
clears the release once a launch has started, and `settle` drops the
release of a closed ticket. A hand `claim` or `launch` on a tick-driven map
now names this command in its `next:` line. Inferring a release from ticket
edits on main was rejected: the hold's own fold edits the ticket too. Plan:
`docs/plans/2026-12-22-rearm-held-ticket.md`.
