+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# claude-fable-5-2 has no built-in price

## Question

`relais report --json` (2026-12-17, window since 2026-12-01) lists
`claude-fable-5-2` under `session_routing.arms[].unpriced_models` for the
`routed` and `shadow` arms. `built_in_prices()` in
`crates/greenlift-core/src/orchestration/pricing.rs` prices
`claude-fable-5-1` only. Fable 5.2 is now the person's default session model,
so every orchestration and session-routing figure leaves its spend out (an
unknown cost, never zero, but the totals read lower than what ran). What are
Fable 5.2's rates, and do they go in the built-in table?

## Look at

- `crates/greenlift-core/src/orchestration/pricing.rs`, `built_in_prices()`
  and its source comment (the pricing page, read 2026-10-07).
- The current Claude pricing page, for `claude-fable-5-2`: input, output,
  cache read, 5-minute and 1-hour cache writes.
- `relais report --json`: `session_routing.arms[].unpriced_models` before and
  after.

## Answer looks like

A `claude-fable-5-2` row in `built_in_prices()` with the rates and the date
they were read, a unit test that it prices, and `unpriced_models` empty for it
in `relais report --json`.
