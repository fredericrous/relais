+++
type = "task"
mode = "afk"
status = "open"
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
