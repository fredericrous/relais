+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Renew or split the 13 size-tree waivers before 2027-03-31

## Question

Filed from f88's Resolution (closed 2026-12-12, PR #868). f88 answered the 13 package-group findings of `greenspotter size --tree` with `holds-until: 2027-03-31` waivers on line 1 of each group's entry file. Those waivers lapse on 2027-03-31, and then the `greenspotter-size-tree` gate goes red for every push. f88 assigns renewing or splitting them to the relais-modularise programme, but that programme has no ticket for it yet. Which of the 13 groups are split below their limit, and which carry a renewed waiver, before the date?

## Look at

- f88's Resolution and `docs/plans/2026-12-12-size-tree-group-waivers.md`
- the 13 entry files: `runner`, `programme`, `coordinator`, `doctor`, `shared_state`, `adapter`, `install`, `context`, `hook` (directory packages), and `prune`, `seed`, `reap`, `quiet` (single files), each with a `holds-until` on line 1
- ADR-0089 (`code.size-signals`) and `relais-modularise`'s size note in `docs/programmes/relais-modularise/map.md`

## Answer looks like

Each of the 13 groups either split below the package limit, or waived again with a new `holds-until` date and reason. `greenspotter size --tree` exits 0 on origin/main on the date the waivers are next checked. Or the relais-modularise map names the ticket that owns it, if it moves there.
