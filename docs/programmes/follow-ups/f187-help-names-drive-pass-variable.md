+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The `--help` text of `claim` and `launch` names `RELAIS_DRIVE_PASS`

## Question

Filed from f162's Resolution (2026-12-15, PR #1069), an accepted gap carried,
not built. `claim` and `launch` now refuse on a tick-driven map unless the drive pass sets `RELAIS_DRIVE_PASS=1`, and their `--help` does not say so. Name the variable and the refusal.

## Look at

- PR #1069 and plan `docs/plans/2026-12-15-hand-driver-backs-off-tick-maps.md`;
- `crates/relais/src/cli/programme/claim.rs`, `launch.rs` and `drive.rs`
  (`RELAIS_DRIVE_PASS`).

## Answer looks like

The `--help` of `claim` and `launch` names the refusal and the variable, with a test pinning the text.

## Resolution

gist: `claim --help` and `launch --help` name the exit 8 refusal on a tick-driven map and `RELAIS_DRIVE_PASS=1`; a test in `programme_claims.rs` pins both.
