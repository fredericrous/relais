+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Native runs ignore the built-in prices, so a new model blocks them

## Question

On 2026-12-22 a run in homelab-preview-operator was refused before any worker
started: `native_unpriced`, `claude-sonnet-5-6` has no `[[pricing.models]]`
entry. That holds homelab follow-up t177. Two gaps cause it:

1. `built_in_prices()` has no row for `claude-sonnet-5-6` or `claude-opus-5-6`.
2. A native run would not read such a row: only the session router calls
   `with_built_in_defaults()`. The native preflight and runtime check use the
   machine's own table alone, so f223's kind of fix does not unblock a run.

Add the two rows, and settle whether native runs fall back to the built-in
list, a machine entry still winning per model. The second part changes a
documented design: the `pricing.rs` header calls the router "the one
exception", and `docs/INTEGRATIONS.md` says the table is updated by hand.
Recommended: fall back, since the cost label already names the built-in list.

Rates per million tokens, read from
platform.claude.com/docs/en/about-claude/pricing on 2026-12-22:

| Model | Input | Output | Cache read | 5m write | 1h write | Fast in / out |
|---|---|---|---|---|---|---|
| `claude-sonnet-5-6` | $2 | $10 | $0.10 | $2.50 | $4 | none |
| `claude-opus-5-6` | $4 | $20 | $0.20 | $5 | $8 | $8 / $40 |

It also holds homelab follow-ups t183 and t189 and greengate follow-up f90; once
the fallback is released and installed, relaunch t177, t183, t189 and f90. On 2026-12-22 `relais doctor` also
reported `claude-fable-5-2` as unpriced, which holds none of them.

## Look at

- `crates/greenlift-core/src/orchestration/pricing.rs`: `built_in_prices()`,
  `with_built_in_defaults()`, the header and `BUILT_IN_PRICES_VERSION`.
- `crates/relais/src/cli/ctx.rs` (`price_table_of`, `machine_pricing_of`,
  `pricing_refusals`) and its callers in `cli/run.rs`, `cli/replay.rs` and
  `cli/native.rs`; `crates/relais/src/runner/attempt.rs` (the backstop).
- `crates/relais/src/doctor/local_state.rs`: the unpriced-model warning.
- `docs/INTEGRATIONS.md` and `docs/SPEC.md` §11 and §23.

## Answer looks like

Both rows, with a test that they price. A native run whose alias resolves to a
model only the built-in list prices passes the preflight and books a known
cost, with a test, and the docs say so; or the fallback is refused with a
reason and only the rows land. Merged and released.

## Resolution

gist: every command prices from the machine's table plus the built-in list, now with Sonnet and Opus 5.6.

decided-by: agent (ADR-0080); reopen: set status = "open" in
docs/programmes/follow-ups/f295-native-runs-use-built-in-prices.md.

- **Rows.** `built_in_prices()` prices `claude-sonnet-5-6` and
  `claude-opus-5-6`; every row was read again on 2026-12-24 and the others are
  unchanged.
- **Fallback: yes.** The one loader every command shares (`price_table_of`)
  fills the models the machine does not price from the built-in list, so runs,
  replay, `native usage`, `usage import`, `report` and the spend measure agree;
  `doctor` applies the same list. A machine entry wins for its model, whole. A
  model neither list names is still refused `native_unpriced`.
- **Why.** The cost label already names the built-in list, and refusing a run
  over a published price protected nobody.
- Tests through the binary: a run, a turn's usage and a session import on
  `claude-sonnet-5-6` with no price table book a known cost, and all three fail
  without the fallback.

Plan: [native-runs-built-in-prices](../../plans/2026-12-24-native-runs-built-in-prices.md).
