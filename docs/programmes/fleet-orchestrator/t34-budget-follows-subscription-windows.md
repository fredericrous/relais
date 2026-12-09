+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The notional budget follows the subscription's windows

## Question

t28 counts notional spend per UTC day. A subscription host is limited by a
rolling 5-hour window and a weekly allowance instead, so a heavy morning can
exhaust a 5-hour window while the day reads 20%, and several days near the
daily budget can exhaust the week with no step ever firing. Should the
notional budget count priced tokens over those windows, and with what sizes?

The person (2026-12-09) asked whether to cap the downshift by time or by
prompt count, and had this ticket filed on the agent's answer: a prompt count
ignores how much each prompt costs, and a clock knows nothing about what is
left. Recommendation:

- Keep priced tokens as the measure (they weight work by its size).
- A rolling 5-hour sum drives the warn and downshift steps; a step is undone
  when the window rolls past the spend that raised it, not at 00:00 UTC.
- A weekly sum is paced across the days: the day's share is what remains of
  the week divided by the days left, so the week's allowance lasts.
- The rate-limit signal stays the only stop on a notional host (t28).
- Window sizes come from the ledger's history (Anthropic publishes none), by
  the same p90 recipe t28 used for USD 370, each with its own env override.
- Real spend (`RELAIS_ORCHESTRATOR_SPEND=real`) keeps t28's UTC-day budget.

## Look at

- `t28-budget-brownout.md` § Resolution (steps, hysteresis, overrides, the p90 recipe).
- `crates/relais/src/programme/budget.rs` and `orchestrator/budget.json`.
- The ledger's `orchestration_usage` table: per-5-hour and per-week sums over
  the imported history, and the rate-limit events, to size the windows.

## Answer looks like

One relais PR: the notional budget reads a rolling 5-hour sum and a paced
weekly share, the larger step of the two applies, both sizes measured from
the ledger with the query in the Resolution, tests for the window roll-off
and the weekly pacing, and `relais orchestrator start` printing both windows.
