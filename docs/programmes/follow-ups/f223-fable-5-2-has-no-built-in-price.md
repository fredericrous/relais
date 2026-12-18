+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `built_in_prices()` prices `claude-fable-5-2` at $8 input, $40 output, $0.20 cache read, $10 and $16 cache writes per million tokens, fast mode $16 / $80; the list's version is now `relais built-in 2026-12-18`.

Rates read from platform.claude.com/docs/en/about-claude/pricing on 2026-12-18. The page gives one value per rate for this model (cache reads at 0.025x input in both its model table and its caching section), so no lower-saving choice was needed. The other seven rows were read again the same day and are unchanged, including the fast rates of `claude-opus-5-5` and `claude-opus-5`; the page's model table now agrees with the $0.10 cache read kept for `claude-sonnet-5-5`, so that note left the source comment.

Checked on this machine's ledger, `relais report --json --since 2026-12-01 --no-import`: the installed relais lists `claude-fable-5-2` under `unpriced_models` for the `routed` and `shadow` arms; the build of this branch lists none in any arm. The unit test `the_built_in_list_prices_fable_5_2` prices one million tokens of each kind at standard and fast speed.

Fog: a cost already stored keeps the version label it was priced under; only figures computed after the release carry the new list. A machine whose `machine.toml` prices `claude-fable-5-2` itself keeps its own entry.
