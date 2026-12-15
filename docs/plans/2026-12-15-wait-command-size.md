---
status: approved
ticket: relais:follow-ups/f166-wait-command-over-size-limit
---
# Split `wait_command` under the size limit

## Goal

`wait_command` in `cli/programme/launches.rs` is at most 100 lines, with no
change to what `wait` prints.

## Steps

1. Move the post-loop match that turns an observed ended session into a
   `SessionResult` into `ended_session`.
2. Verify with `cargo check` and the `launches` tests.
3. Close the ticket with a Resolution.
