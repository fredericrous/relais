+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2027-03-31"
+++
# The size-tree group waivers lapse on 2027-03-31

## Question

Filed from f88's Resolution (PR #868, 2026-12-12). The 13 package-group
waivers (`// holds-until: 2027-03-31 — <reason>` on line 1 of each group's
entry file) expire on 2027-03-31. After that date the
`greenspotter-size-tree` gate reports those 13 groups again on every push.
The plan assigns renewal or splitting to the relais-modularise programme,
but no ticket there exists yet. Who renews them, and how: split each group
toward relais-modularise's 700-line target, or renew the waivers with a new
date?

## Look at

- f88's Resolution and its plan `docs/plans/2026-12-12-size-tree-group-waivers.md`
- `greenspotter size --tree` on origin/main, and the 13 entry files named
  by the waiver comments
- `docs/programmes/relais-modularise/map.md`, its size note
- f120 (the gate red after the waivers)

## Answer looks like

A Resolution that names the split or the renewal for each group, with
`greenspotter size --tree` passing on origin/main past the new date; or a
ticket in relais-modularise that takes it over, with this ticket closed to
point there. The decision is due before 2027-03-31.
