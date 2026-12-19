+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A release-note line says a hand `claim`/`launch` on a tick-driven map exits 8

## Question

Filed from f162's Resolution (2026-12-15, PR #1069), an accepted gap carried,
not built. Since #1069 a hand `claim` or `launch` on an `approved` or `standing` map exits 8 (nothing claimed, nothing started). Add a line to the changelog's Unreleased notes saying so, and how to drive by hand (`pause` the map).

## Look at

- PR #1069 and plan `docs/plans/2026-12-15-hand-driver-backs-off-tick-maps.md`;
- `crates/relais/src/cli/programme/claim.rs`, `launch.rs` and `drive.rs`
  (`RELAIS_DRIVE_PASS`).

## Answer looks like

An Unreleased changelog bullet names the exit 8 refusal and the `pause` way out.

## Resolution

gist: the Unreleased changelog now says a hand `claim`/`launch` on an approved or standing map exits 8, and to use `relais programme drive <slug>` to work by hand: `pause` stops the tick but also refuses a hand claim of a new ticket. The refusal's `next:` line points at `pause`; folded into [f271](f271-refusals-name-the-right-next-command.md).
