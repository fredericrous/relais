+++
type = "task"
mode = "afk"
status = "open"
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
