+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

held: PR #1129 (branch `prog/follow-ups/f186-release-note-hand-claim-refused-on-tick-map`,
head `c0b6fd0`) is green but behind `origin/main`, and its session spent its
three rebase rounds. Rebase, land and merge-when-green remain. The tick's event
run (2026-12-17) could not relaunch it: `claim` exits 8 "driven by the tick"
(f210). On rebase, check the id of the branch's `f211-refusal-next-line-names-drive`:
another branch, `prog/follow-ups/f211-launch-help-exit-codes`, uses f211 too.
