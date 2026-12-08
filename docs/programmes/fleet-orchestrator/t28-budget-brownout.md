+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t23-orchestrator-stop-start", "t27-tick-drives-programmes"]
repos = ["relais"]
+++
# The tick warns, then moves to cheaper models before it stops

## Question

t23's ceiling is one hard stop: at USD 25 a UTC day the tick stops starting
and resuming sessions, and the stop stays across days until a person runs
`relais orchestrator start`. On this Mac the sessions run on a subscription,
so that dollar figure is a notional price and the stop halts unattended
programmes over money nobody spends. Replace it with a graded budget that
warns, then moves sessions to a cheaper model, and stops only where the
spend is real. Decided by the person on 2026-12-08:

- **One policy, a budget per deployment.** blue-factory (API key, real
  spend) counts USD and keeps t23's hard stop at 100%. The local host
  counts price-weighted tokens per UTC day and has no spend stop; only a
  rate-limit signal from the session stops work there.
- **Thresholds** (to tune): warn at 70%; at 85% ticket worker sessions and
  their relais workers launch on the cheaper model (Opus to Sonnet); at 95%
  the driver and the per-event model runs (t27) move as well; at 100% stop
  (blue-factory only). Hysteresis: a step is undone only once the spend
  falls back under the threshold below it (a new day).
- **The warning is information, not a wait.** It writes one
  `events.jsonl` line (`budget_warn`, `budget_downshift`) that t19 pages,
  naming the threshold, the spend and what moves next. No timer, no signal
  to answer.
- **An override is written before the run, never asked during it.** A
  front-matter key in a ticket or a map, `model_floor = "opus"` (never
  move below it) or `budget_downshift = "never"`; a ticket's key beats its
  map's. A key that holds a step back logs `budget_downshift_skipped` with
  the file that held it. `relais programme check` validates the keys.
- **A model changes only at a boundary**: a launch, a resume or the next
  ticket, never inside a running session, because the prompt cache is per
  model.
- **Escalation under pressure climbs once.** While a downshift step is on,
  a relais task that fails at the capped model may escalate one rung back
  up once; a second failure holds the ticket as `held: budget`, resumed
  on the next UTC day.
- **The spend is no longer a lower bound for these steps.** A session
  with an unknown cost adds an estimate (its tokens at its model's price, or
  the median of its ticket type) instead of zero, and `spend.json` says
  which rows are estimated.
- **The local daily token budget** is sized from a week of past
  `orchestration_usage` rows, not picked now: the run proposes the figure
  and its recipe in the Resolution.

## Look at

- t23's Resolution and `crates/relais/src/programme/orchestrator.rs`
  (`parse_ceiling`, `ceiling_stop`, `spend.json`, `events.jsonl`).
- `Launch.model` in `crates/relais/src/programme/launch/claude_code.rs`,
  where a launch already passes `--model`.
- The routing ladder and escalation: `crates/greenlift-routing/src/route/`
  (`ladder.rs`, `rung.rs`) and `crates/relais/src/runner/spend.rs`.
- How a deployment is told apart (blue-factory against the local host):
  t07's Resolution, and in the blue-factory repository how its sessions
  start and authenticate (API key against subscription).
- follow-ups f51 (hook-admitted spawns and the ceiling): its answer decides
  whether interactive spawns count here.

## Answer looks like

A merged change, with SPEC's "Kill switch and daily spend ceiling" section
rewritten to the graded budget, and tests that show: with a scratch budget,
the tick logs `budget_warn` at 70%; the next launch past 85% passes the
cheaper `--model` while a running session keeps its model; a ticket with
`model_floor = "opus"` launches on Opus and logs the skip; a task that fails
twice under the cap holds as `held: budget`; locally no spend stop is
written at 100%, on blue-factory one is. The Resolution gives the local
token budget and the week of data it came from.

## Resolution

gist: The spend ceiling is a graded budget: `budget_warn` at 70%, ticket sessions on `--model sonnet --budget-cap implementation` at 85%, the driver resume and large event model on sonnet at 95%, and a stop at 100% only on billed spend (`RELAIS_ORCHESTRATOR_SPEND=real`, inferred from `ANTHROPIC_API_KEY`); the local host's budget is USD 370 of priced tokens a day.

- One measure for both deployments: the ledger's priced cost of the day's
  launched sessions and model runs. `RELAIS_ORCHESTRATOR_SPEND=real|notional`
  says whether it is billed (unset: `real` iff `ANTHROPIC_API_KEY` is set).
  Budget: `RELAIS_ORCHESTRATOR_DAILY_BUDGET_MICROS`, else t23's
  `..._DAILY_CEILING_MICROS`, else USD 25 (real) or USD 370 (notional). The
  t23 trip still runs every tick on real spend, so a lift and a re-trip work
  as before.
- `orchestrator/budget.json` keeps the UTC day's step, which only rises in a
  day; each step appends one `budget_warn` or `budget_downshift` line (event
  first, then the record), information only.
- Overrides `model_floor` and `budget_downshift = "never"` are read from a
  ticket and from the map (ticket wins, key by key), checked by `relais
  programme check`, and a held-back step logs `budget_downshift_skipped`
  with the file. A driver resume ignores map overrides (one driver holds
  claims across maps).
- The cap reaches routing as `RELAIS_BUDGET_CAP` → `RunConfig.tier_cap`: the
  start is clamped to the implementation tier, the one escalation rung
  stays, and a floor above the cap blocks as `model_unavailable`. A capped
  run whose escalation fails prints `held: budget cap reached; the
  driver relaunches after 00:00 UTC`; the session reports `HELD budget`, the drive pass logs `budget_held`
  and relaunches once on a later UTC day, and a second budget hold is an
  ordinary held event.
- Unknown costs: an unimported session or an unpriced row adds the median
  day spend of its group (ticket sessions or model runs), else of all;
  `spend.json` lists them in `estimated` with `estimate_micros`.
- Local budget, USD 370 notional: the p90 (nearest rank) of the days with
  rows in 2026-11-24..12-07. Daily USD: 160.48, 128.41, 369.64, 36.08,
  98.11, 71.06, 169.80, 159.40, 184.16, 375.79; 12-02..12-05 have no rows
  (an import gap), 12-08 was partial. The population is every imported
  session, interactive ones included, so it is an upper bound on the
  launched sessions' spend. Recipe: `sqlite3 -readonly
  ~/.local/state/relais/ledger.sqlite "SELECT substr(at,1,10) d,
  count(DISTINCT session_id), round(sum(cost_micros)/1e6,2) FROM
  orchestration_usage WHERE at >= '<start>' GROUP BY d"`, then the 9th of
  the 10 sorted values.
- Not decided here: follow-ups f51 is still open, so interactive
  (hook-admitted) spawns are not counted. blue-factory starts no programme
  sessions yet; when it does, its tick needs `ANTHROPIC_API_KEY` or
  `RELAIS_ORCHESTRATOR_SPEND=real`. No rate-limit signal is read (fog).
- Plan and verification record: `docs/plans/2026-12-08-budget-brownout.md`.
