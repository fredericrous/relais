+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Type the herdr errors and the object kind

## Question

`herdr.rs`: herdr errors are `String` and `is_not_found` matches message text; `close_one` and `Closing::close` take the object kind as `&str`. Add a typed `HerdrError {operation, cause, not_found}` set where `Cli` reads the reply, and a `Kind` enum (f190 lang:rust review #1 and #3).

## Look at

- `crates/greenlift-programme/src/programme/herdr.rs` (`is_not_found`, `close_one`, `Closing::close`)

## Answer looks like

`HerdrError` and a `Kind` enum replace the strings, and `not_found` is set from the reply.

## Done when

- No `is_not_found` text match remains.
- The repository's tests pass.
