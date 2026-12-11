+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The size-tree push gate fails on files a change does not touch

## Question

The `greenspotter-size-tree` push gate failed on fleet-orchestrator t36's
push (#862) on `crates/relais/src/prune.rs`, `seed.rs`, `reap.rs` and
`quiet.rs`, none of which the PR touched (on origin/main they are 1498,
1151, 631 and 759 lines). The land went through anyway. A gate that fails
on every push for main's own tree trains each session to land past it.
Which is right: split or waive those files (relais-modularise's 700-line
target, ADR-0089's 1000-line ratchet with `holds-until:` waivers), or make
the gate read only the files a push changes?

## Look at

- The gate's definition in the greengate config and what
  `greenspotter size` reports on origin/main.
- decisions ADR-0089 (`code.size-signals`) and the size note in
  `docs/programmes/relais-modularise/map.md`.
- How the land went through with the gate red (#862's session).

## Answer looks like

The gate passes on origin/main's tree, by waivers or splits in relais or by
a gate change filed in the repository that owns it, and a push that adds
lines to an over-limit file still fails.
