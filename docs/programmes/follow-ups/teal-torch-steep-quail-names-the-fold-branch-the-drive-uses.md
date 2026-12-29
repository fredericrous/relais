+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# steep-quail names the fold branch the drive uses

## Question

fleet-orchestrator's open ticket steep-quail
(`docs/programmes/fleet-orchestrator/steep-quail-an-ended-session-is-folded-once-by-either-tick.md`)
still names the fold branch `fold-<session8>`. Since thin-pier (PR #1587), the
drive names it `prog/<slug>/<id>-<session8>-fold`.

Align steep-quail's text with the new name, through a run of the
fleet-orchestrator programme (this map does not edit that ticket).

## Look at

- steep-quail's ticket file, above.
- `crates/greenlift/src/cli/programme/drive/runs.rs`, where the fold branch is
  named.

## Answer looks like

steep-quail on main names `prog/<slug>/<id>-<session8>-fold`.

Found by thin-pier's session (PR #1587).
