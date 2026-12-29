+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# lease lost next line depends on the case

## Question


When the row names a session another node launched, `greenlift programme
holders` may list nothing, so the `next: greenlift programme holders` line
that follows `lease lost` misleads. Make the `next:` line depend on the case:
for a row naming a session another node launched, print
`next: on <node>, greenlift programme drive <slug>`; keep the holders line
for a live hold by another holder.

Filed by the fold of dual-elm (PR #1600), from its leftovers.

## Look at

- `crates/greenlift/src/cli/programme/drive/fleet.rs`: `renew_lease`. It can
  tell the cases apart from `self.fleet_rows.row(id)` and
  `tick::launched_elsewhere`, without changing `Renewal`.

## Answer looks like

Both `next:` lines are pinned in a test, one per case.

## Resolution

gist: the `next:` line after `lease lost` names the other node's drive when the row names a session that node launched.

`renew_lease` (`crates/greenlift/src/cli/programme/drive/fleet.rs`) prints
`next: on <node>, greenlift programme drive <slug>` when the lost holder is the
session another node launched on the row the pass read, held or not. Any other
holder keeps `next: greenlift programme holders`. `Renewal` is unchanged.

The `lease-lost-<id>` marker now holds the node too: when the row changed after
the pass read it, the first notice names no node and the next tick says it once
more with the node. Tests in `drive/fleet/tests.rs`, on a `FakeState`, pin each
line, that race, and a stale row that must not name a node. Plan:
[lease lost next line](../../plans/2026-12-29-lease-lost-next-line.md).
