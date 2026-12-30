+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# close cobalt-pagoda, done by PR #1677

## Question

Filed by the fold of fleet-orchestrator's happy-stork (PR #1677), from that
session's leftovers.

PR #1677 did what
[cobalt-pagoda](cobalt-pagoda-greencrag-check-overlap-on-greenlift-view-tui.md)
asks: `work-programme-tickets` now lists `crates/greenlift-view/src/*.rs`, and
`watch-host-slots` alone owns `crates/greenlift-view/src/tui/`. Confirm that
`greencrag check` on main reports no overlap error, then close cobalt-pagoda
with a Resolution that names PR #1677.

## Look at

- `greencrag check` on main.
- The happy-stork Resolution,
  `docs/programmes/fleet-orchestrator/happy-stork-work-programme-tickets-names-the-stderr-causes-a.md`.

## Answer looks like

cobalt-pagoda reads `status = "closed"` on origin/main, with a Resolution
naming PR #1677, and `relais programme check` exits 0.
