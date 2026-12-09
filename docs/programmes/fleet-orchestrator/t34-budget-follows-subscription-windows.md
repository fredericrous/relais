+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: On notional spend the brownout reads a rolling 5-hour window (USD 102, its step falls as the window rolls) and a weekly allowance (USD 5026, Monday 00:00 UTC) paced across the days left; the larger step applies, and real spend keeps t28's UTC-day budget.

- Measure: priced tokens, as t28. The tick imports once and sums twice:
  since 00:00 UTC (the day) and since now - 5 h (the window, whose sessions
  reach back past midnight). `spend.json` gains `window_micros`.
- Steps: the 5-hour window's step is measured afresh each tick and falls as
  the window rolls past its spend, with one `budget_lift` line; a window step
  re-entered within 5 hours of its page enters silently. The week's step is
  today's spend against today's share, `(week - spent before today) / days
  left`, and only rises within a UTC day. `budget.json` keeps both parts and
  8 days of totals for the pace. The larger part is the step in force.
- Overrides: `RELAIS_ORCHESTRATOR_WINDOW_BUDGET_MICROS` and
  `RELAIS_ORCHESTRATOR_WEEKLY_BUDGET_MICROS` (a positive number, else a
  warning and the default). On notional the daily variables are not read.
  `start --ceiling-micros` replaces today's share; the window still holds.
- No stop on notional spend, as t28. The tick reads no rate-limit signal;
  the 429s below were read from transcripts once, to size the window.
- Sizes (every imported session, interactive included: an upper bound on
  the tick's own spend, as t28):
  - 5 hours, USD 102: p90 (nearest rank) of the trailing 5-hour sums at
    each hour with rows, 2026-11-24..12-08, 201 samples, USD 102.22. The
    whole history's p90 (1297 samples) is USD 232.64, but the five
    "This request would exceed your account's rate limit" 429 onsets
    (2026-11-17T21:46, 11-20T13:18, 11-20T16:51, 11-22T03:30, 11-26T04:22)
    came at 5-hour sums of USD 115, 90, 109, 277 and 38 (median 109), so
    the recent p90 is the one that downshifts before the limit.
  - week, USD 5026: the 9th of the 10 full ISO weeks 2026-09-21..11-29
    (sorted 455.75, 1352.75, 1613.21, 2401.64, 2942.11, 3051.72, 3970.42,
    4465.09, 5026.27, 5314.24; the week of 11-30 holds the 12-02..12-05
    import gap). No 429 names a weekly limit, and 429s came at week-to-date
    sums from USD 810 to 4369, so no weekly figure was observed; the pace
    binds only after days of near-full windows.
  - Recipe, 5 hours (`$1`, `$2` the range):
    `sqlite3 -readonly ~/.local/state/relais/ledger.sqlite "WITH h AS
    (SELECT strftime('%Y-%m-%dT%H',at) hr, sum(cost_micros) c FROM
    orchestration_usage WHERE at >= '$1' AND at < '$2' GROUP BY hr), w AS
    (SELECT a.hr, sum(b.c) s FROM h a JOIN h b ON b.hr >
    strftime('%Y-%m-%dT%H', datetime(replace(a.hr,'T',' ')||':00:00','-5
    hours')) AND b.hr <= a.hr GROUP BY a.hr), r AS (SELECT s, row_number()
    OVER (ORDER BY s) n, count(*) OVER () k FROM w) SELECT k, s/1e6 FROM r
    WHERE n = CAST((0.9*k + 0.9999) AS INT)"`.
  - Recipe, week: `... "SELECT strftime('%Y-%W', at) wk,
    min(substr(at,1,10)), sum(cost_micros)/1e6 FROM orchestration_usage
    GROUP BY wk"`, then the 9th of the 10 sorted full weeks.
  - Recipe, 429 onsets: the `"isApiErrorMessage":true` lines of
    `~/.claude/projects/**/*.jsonl` whose text holds `limit`; the 5-hour and
    week-to-date sums at each onset come from the same table with
    `at >= <onset> - 5 hours` and `at >= date(<onset>, 'weekday 1', '-7
    days')`.
- Known limits: the first week after the upgrade is generous (unrecorded
  days count 0), and a day the tick did not run counts 0. Spend imported
  after its UTC day ended (at most one 60 s tick) is not added back.
- Not decided here: `held: budget cap reached; the driver relaunches after
  00:00 UTC` still names the UTC day on notional spend.
- Plan and verification record:
  `docs/plans/2026-12-09-budget-follows-subscription-windows.md`.
