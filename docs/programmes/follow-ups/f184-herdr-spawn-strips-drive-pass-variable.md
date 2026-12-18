+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The herdr spawn strips `RELAIS_DRIVE_PASS`

## Question

Filed from f162's Resolution (2026-12-15, PR #1069), an accepted gap carried,
not built. The drive pass sets `RELAIS_DRIVE_PASS=1` on its children, and its other children (the herdr viewer panes, `reap`) inherit it, so a hand `claim` typed in a viewer pane passes the tick-driven refusal. Strip the variable where herdr spawns a pane.

## Look at

- PR #1069 and plan `docs/plans/2026-12-15-hand-driver-backs-off-tick-maps.md`;
- `crates/relais/src/cli/programme/claim.rs`, `launch.rs` and `drive.rs`
  (`RELAIS_DRIVE_PASS`).

## Answer looks like

A pane spawned by herdr does not carry `RELAIS_DRIVE_PASS`, with a test; the pass's own `claim` and `launch` still carry it.

## Resolution

gist: the `herdr` child runs with `RELAIS_DRIVE_PASS` removed, so panes it spawns do not carry it; the pass's own `claim` and `launch` still do.

`Cli::call` in `herdr.rs` calls `env_remove(PASS_ENV)`; a stub-herdr test sets the variable in the parent and reads it unset in the child.
