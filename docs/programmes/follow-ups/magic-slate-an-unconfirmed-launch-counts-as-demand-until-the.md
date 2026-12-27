+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# An unconfirmed launch counts as demand until the next pass when a ticket is charged to a full repository

## Question


In the drive's start walk, a launch that is not yet confirmed can still count as one unit of demand until the next pass, when the map also has a ticket charged to a full repository. This predates PR #1517 (wooden-kite), whose session left it unfixed (`decided-by: agent (ADR-0080)`). Reproduce it in a walk test, say whether the demand figure is wrong, and fix it if so.

## Look at
- The drive start walk and its demand count (`crates/relais/src/cli/programme/drive/queue.rs`, `start.rs`).

## Answer looks like
- A walk test showing the demand figure with an unconfirmed launch and a ticket charged to a full repository; a fix if the figure is wrong.
