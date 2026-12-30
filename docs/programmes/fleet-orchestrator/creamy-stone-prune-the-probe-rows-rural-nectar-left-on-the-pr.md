+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# prune the probe rows rural-nectar left on the primary

## Question

From rural-nectar (greenlift PR #1685), filed by its fold.
rural-nectar left ticket rows on the deployed primary under the repository key
`probe:rural-nectar`, and beats for the nodes `probe-a` and `probe-b`. All their
holds are released and no map uses them. Remove them, and only them, as
[pine-castle](pine-castle-prune-the-seven-probe-rows-stoic-brick-left-on-t.md) did.

## Look at

- The primary's rows under that key and the two nodes' beats, listed before any delete.
- `~/.claude/greenbelay/attestations/rural-nectar/`: the evidence. Keep it.

## Answer looks like

A listing names exactly those rows, all released; they are removed in one
transaction that rolls back on any other count, and a listing after shows none
and no other row changed.
