+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A ticket closure does not conflict in the map

## Question

Each ticket closure appends a line to the map's `## Decisions so far`, so sibling closures conflict there: 9 of 19 homelab rebases in the agents-many-nodes drive (t16). Can `relais programme` build that list from the closed tickets' Resolutions, so a ticket agent edits only its own ticket file, and `relais programme check` stops requiring a hand-written line?

## Look at

- t16's Resolution; the "Who writes the map" section of `claude-plugin/skills/programme/SKILL.md`.
- `relais programme check` and where it requires `(<id>.md)` under Decisions so far.

## Answer looks like

Two sibling ticket closures merge in either order with no conflict in `map.md`, the Decisions list still shows both, and the skill's protocol step 3 no longer tells the agent to edit the map.
