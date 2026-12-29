+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric", "homelab"]
+++
# Release relais-fabric with the schema line naming the cause and roll it in homelab

## Question


relais-fabric PR #39 (gentle-lens: the start-up lines print the SQLSTATE and
Postgres message) is merged on main but not released. Cut the next
relais-fabric release that carries it (or fold the step into an open release
ticket) and roll it in homelab, as grim-cork did. Check first whether the
next `FABRIC_N` is already taken.

Filed by the fold of gentle-lens (its leftovers, 2026-12-29).

## Look at

- gentle-lens's Resolution ("Live. Not released").
- grim-cork's Resolution, for the release and pin steps it took.
- The `tag-release` skill.

## Answer looks like

A relais-fabric release tag carrying #39 is published and the homelab
`relais-primary` deployment runs it.
