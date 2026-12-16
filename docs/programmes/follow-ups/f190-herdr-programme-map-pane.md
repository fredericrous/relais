+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Each programme tab in herdr shows its ticket map

## Question

Asked by the person on 2026-12-16: the tick opens a herdr space per
repository and a tab per programme, with one follower pane per running
ticket session, but nothing shows where those sessions sit in the
programme. They want one pane per programme tab that draws every ticket of
the programme as a graph, in the terminal, scrolled horizontally, with the
window kept on the tickets being worked ("if working on t12 and t21, focus
on t12 unless both can fit the window"). A feature map comes later.

## Look at

- `crates/relais/src/programme/herdr.rs`: `open`, `split_pane`, `reap`,
  `close_up`, `sessions_from_records`.
- `crates/relais/src/cli/programme/launch.rs`: `open_pane_for`.
- `crates/relais/src/cli/programme.rs`: `frontier_command`, the read path
  to copy.
- `docs/plans/2026-12-16-herdr-programme-map-pane.md`: the approved plan.

## Answer looks like

`relais programme graph <dir>` draws the programme's tickets by dependency
depth, worked tickets in view, and every programme tab the tick opens
carries it in a `map` pane that closes with the tab.
