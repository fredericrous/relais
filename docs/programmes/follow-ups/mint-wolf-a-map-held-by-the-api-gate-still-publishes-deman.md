+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A map held by the API gate still publishes demand

## Question


After PR #1519 (loyal-gem), a map whose starts are held by the API gate may still publish its ready tickets as demand, and other maps yield places to that demand, so places can stay idle that no outage holds. An implementation-review finding the session left unfixed. Check whether a gate-held map should publish its demand, and change it if not.

## Look at
- `close_line` in `crates/greenlift/src/cli/programme/drive/queue.rs`, and the gate in `drive/api.rs`.

## Answer looks like
- A walk test with the gate tripped and a second map's tickets ready, showing whether the second map yields; a fix if it should not.
