+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# lease lost names a session that may hold no lease

## Question


`lease lost … held by <session>` can name a session that holds no lease, so
`greenlift programme holders` may list nothing for that ticket. Reword
`renew_lease` (`drive/fleet.rs`) to say the row names the session.

Filed by the fold of flat-candle (PR #1594), from its leftovers.

## Look at

- `crates/greenlift/src/drive/fleet.rs`: `renew_lease`.

## Answer looks like

The message says the row names that session; a test pins the wording.

## Resolution

gist: `lease lost <slug> <id>` now says `the row names <session>`, not `held by`.

`renew_lease` (`crates/greenlift/src/cli/programme/drive/fleet.rs`) prints
`greenlift: lease lost <slug> <id>: the row names <holder>; two sessions may be
on it` for both ways `tick::renew` answers `Lost`: a live hold by another
holder (a session or a task), or a session another node launched, which may
hold no lease. `running_sessions_are_renewed_and_a_lost_lease_is_said_once`
pins the line. `docs/cli.md` and `docs/shared-state.md` say the same, and the
second adds that `greenlift programme holders` may list nothing for an unheld
row. The `next: greenlift programme holders` line is unchanged: a per-case
`next:` line is a leftover of this ticket, not yet filed (the fold files it). Plan:
[lease lost names the row](../../plans/2026-12-29-lease-lost-names-the-row.md).
