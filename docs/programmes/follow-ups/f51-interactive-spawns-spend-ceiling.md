+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Hook-admitted spawns and the daily spend ceiling

## Question

An-t28 (2026-11-26): hook-admitted (interactive) agents settle at their reservation, `dispatch_reserve_micros`, which defaults to 0, so their real cost reaches neither the ledger nor the shared counter, even with a daemon. Should interactive spawns count against the daily spend ceiling, and if so, from which cost source?

## Look at

- `dispatch_reserve_micros` in `crates/greenlift-policy/src/policy/mod.rs` and where admission reads it.
- The settle path for hook-admitted agents in `crates/relais/src/hook/` and `coordinator`.

## Answer looks like

Two to four options with a recommendation (count them at settle from the session's usage, keep them out and say so in `relais status`, or a non-zero default reservation), ready for the person to pick.
