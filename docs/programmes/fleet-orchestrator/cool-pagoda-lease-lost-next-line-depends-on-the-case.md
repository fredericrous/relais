+++
type = "task"
mode = "afk"
status = "open"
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
