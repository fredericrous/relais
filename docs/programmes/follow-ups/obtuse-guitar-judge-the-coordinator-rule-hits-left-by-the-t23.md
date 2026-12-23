+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Judge the coordinator rule hits left by the t23 split

## Question

Pre-existing rule hits that the t23 split moved unchanged: `let _ =` with a reason on the prior line (`connection.rs`, `election.rs`), `.ok()` discards (`connection.rs` tests helper), `&mut` out-parameters (`handle`, `handle_connection`, `group_tick`, `sweep_tick`), and a `_ =>` arm on `Request` in `client.rs`. Judge each.

## Look at

- `crates/relais/src/coordinator/connection.rs`, `election.rs`, `client.rs`
- `docs/programmes/follow-ups/f289-lint-moved-programme-code.md` for the same shape on the t36 code

## Answer looks like

For each hit: fixed, or kept with a stated reason.

## Done when

- Every listed hit has a verdict.
- The repository's lint passes.
