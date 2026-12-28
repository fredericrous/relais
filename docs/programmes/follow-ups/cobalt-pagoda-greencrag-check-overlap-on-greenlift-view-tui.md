+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# greencrag check overlap on greenlift-view tui

## Question


Filed by the fold of fleet-orchestrator's solar-turtle (PR #1565), from that session's leftovers.

`greencrag check` exits 1 on main with two overlap errors: the path
`crates/greenlift-view/src/tui` belongs to both `watch-host-slots` and
`work-programme-tickets`. Split the entries so that only one feature file
owns it.

## Look at

- `greencrag check` output (the two overlap errors).
- `features/watch-host-slots.md` and `features/work-programme-tickets.md`,
  their file lists for `crates/greenlift-view/src/tui`.

## Answer looks like

Each path under `crates/greenlift-view/src/tui` has one owning feature file,
and `greencrag check` reports no overlap error.

## Resolution
