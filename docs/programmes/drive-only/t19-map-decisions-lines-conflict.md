+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/drive-only/t19-map-decisions-lines-conflict.md

gist: the map's Decisions list is derived on read from the closed tickets' Resolutions, so a closure edits only its own ticket file and `check` no longer requires a map line.

Chosen: derive on read, not a generated block in `map.md` (a block each closer regenerates conflicts like the lines did) and not a check that is merely lenient (the list would be lost). `relais programme show` ends with a `Decisions` section: each closed ticket in id order with its `gist: <line>` (else the first line after `decided-by:`, else `(no gist)`), and `show --json` carries `decisions` and `map_notes`. Hand-written lines stay valid and print under Map notes when they link no closed ticket, so every existing map in the fleet (homelab, amont, greenbelay) keeps passing `check`: a closed ticket needs only its `## Resolution`. The skill's "Who writes the map" and protocol step 3 no longer tell the agent to edit the map; it names relais newer than v0.99.0 as the minimum, because an older `check` still asks for the line.

This ticket's own line stays in the map for that reason: main's `check` still required it when this PR was pushed.

Cost: 3 rebases of #689 at about 30 minutes each, the evidence the driver gave.
