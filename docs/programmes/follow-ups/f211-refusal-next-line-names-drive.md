+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The tick-driven refusal's `next:` line should name `drive`, not `pause`

## Question

Filed from f186's review. The hand `claim`/`launch` refusal ends with `next: set `pause` in map.md to drive by hand`, but a paused map also refuses a hand claim of a new ticket, so the advice leads to a second exit 8. Point the line at `relais programme drive <slug>`.

## Look at

- `crates/relais/src/cli/programme.rs` (`refuse_tick_driven`, the `next:` line);
- `crates/relais/tests/programme_claims.rs` (the `contains("pause")` assertion).

## Answer looks like

The `next:` line names `relais programme drive <slug>`, the test asserts it, and `drive` is shown to claim and launch on an approved map.
