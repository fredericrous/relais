+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A corrupt `footprints.json` stops measuring until a reap runs

## Question

The worktree budget reads its footprint from
`<state>/orchestrator/footprints.json`. A corrupt file is moved aside only by
a reap's `record`. Until a reap runs, each drive pass warns and measures
nothing, so no footprint is recorded at a session's end or before a
give-back, and the budget has no measure to clamp with.

Should a drive pass that finds a corrupt file move it aside itself and start
measuring again, or should it keep the warning and leave the file for a reap?

## Look at

- `crates/greenlift-programme/src/programme/worktree_budget.rs`: the read of
  `footprints.json` and its warning.
- The `record` path that moves a corrupt file aside.
- f200's Resolution, the footprint section and its follow-up list.

## Answer looks like

A test writes a corrupt `footprints.json`, runs one drive pass, and checks
that the file is moved aside and a new footprint is measured. Before the
change, the same test finds the file unmoved and no measurement.
