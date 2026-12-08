---
status: done
branch: prog/fleet-orchestrator/t28-budget-brownout
repos: [relais]
adrs: [ADR-0097]
ticket: relais:fleet-orchestrator/t28-budget-brownout
plan-id: p-01M9BAG9DMQXNRAYN4CVPGZNK0
---
# The tick warns, then downshifts, before it stops

## Review panel

👉 **Decide:** none — approve if a graded budget (warn 70, downshift 85/95, stop 100 on real spend only) replaces t23's stop.
📍 relais · 5 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** the cap rides `RunConfig` into preflight routing, clamped among eligible tiers; the real-spend stop stays per tick; atomic `budget.json`, event first.
**Verdicts:** 4 approve-with-changes twice; codex 3 high applied; 12 carried; words 1278 → 1830 (×1.43, high fixes and contradictions); remove 0, merge 0.
📄 Full reviews: [2026-12-08-budget-brownout.reviews.md](2026-12-08-budget-brownout.reviews.md)

## Picture

```
tick (watch, every 60 s)
  spend = launched sessions + model runs (+ estimates)
  step  = max(today's step, step_for(spend / budget))   budget.json
   <70%  normal
   >=70  warn          -> budget_warn (once a day)
   >=85  downshift     -> budget_downshift; ticket launch --model
                          sonnet, RELAIS_BUDGET_CAP for relais runs
   >=95  downshift_all -> budget_downshift; driver resume and the
                          large event runs -> sonnet
   >=100 real: t23 ceiling stop; notional: one `over` line, no stop
  model_floor / budget_downshift="never" -> budget_downshift_skipped
  relais run under cap: start tier clamped, one escalation, then
  `held: budget` -> ticket waits one UTC day
```

The tick measures and picks the day's step. Threshold notifications happen
only at step boundaries. On every tick, independently of a step rise,
real-spend stop enforcement checks the effective ceiling and today's lift
under the orchestrator lock. A lift permits its recorded spend, but further
spend can trip again even while the step remains `over`; a failed stop-file
write is retried on the next tick. Preserve existing stops. Test both
same-day lift/re-trip and stop-write failure/retry with fake I/O and an
injected clock, without repeating threshold notifications.

## Goal

Replace t23's single USD 25 hard stop with a graded daily budget, so the
subscription-billed laptop never halts unattended programmes over money
nobody spends, while a deployment that pays per token (blue-factory, API
key) keeps its hard stop. The tick warns at 70%, moves ticket sessions and
their relais workers to the cheaper model at 85%, moves the driver and the
per-event model runs at 95%, and stops at 100% only where the spend is
real. Every step is one `events.jsonl` line t19 pages; nothing waits.

## Non-goals

- A rate-limit signal from the session as the local stop: none exists
  today. Locally, no spend stop is written; the signal is a follow-up.
- Whether interactive (hook-admitted) spawns count: follow-ups f51 is still
  the person's open question. The measured population stays t23's:
  sessions in launch records and the tick's own model runs.
- A second pricing path. "Price-weighted tokens" is the notional cost the
  ledger already prices (`cost_micros`): tokens weighted by their model's
  price. One measure, one code path; only the budget figure and the 100%
  action differ per deployment.
- Changing a running session's model: a model changes only at a launch, a
  resume or the next ticket (the prompt cache is per model).
- blue-factory's repository: nothing there starts relais sessions yet (its
  tracked files are beacon tools and a Dockerfile). Its deployment sets the
  env var below when it does.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

**Deployment.** `RELAIS_ORCHESTRATOR_SPEND=real|notional` says which spend
the tick counts. Unset, it is `real` when `ANTHROPIC_API_KEY` is set and
non-empty in the tick's environment (Claude Code bills that key), else
`notional`. Any other value is a one-line warning, once per day, naming the value and the inferred default (`RELAIS_ORCHESTRATOR_SPEND="x" is not real|notional; using notional (inferred)`).

**Budget figure.** `RELAIS_ORCHESTRATOR_DAILY_BUDGET_MICROS` (the old
`RELAIS_ORCHESTRATOR_DAILY_CEILING_MICROS` is still read when the new one is
unset). Default: USD 25 for `real` (t23's figure), USD 370 notional for
`notional` (sized from the ledger: 2 of 10 days with rows, 370 and 376 USD, reach 100%; the 70% line is USD 259; the recipe is in the ticket's
Resolution). Precedence: `relais orchestrator start --ceiling-micros`
(t23's lift, for that UTC day), then the new env var, then the old one, then
the default. An unparsable value is t23's once-a-day warning and the default:
a typo in the tick's environment must not stop or downshift anything.

**Steps.** `step_for(spend, budget)`: below 70% `normal`; from 70% `warn`;
from 85% `downshift`; from 95% `downshift_all`; from 100% `over`. Thresholds
are constants in basis points (to tune). The tick keeps
`orchestrator/budget.json` `{day, step}`: within a UTC day the step only
rises (the spend only grows, and a re-measure that reads lower never undoes
a step); a new day starts at `normal` and is measured afresh. A step is
undone only by the day changing, which is the ticket's hysteresis.
`budget.json` is written to a temp file, fsynced and renamed, so a SIGINT or
SIGTERM leaves the old file whole. An unparseable file keeps the last known
step and logs one stderr line; it never resets to `normal`. The tick appends
the event first, then writes `budget.json`: a crash between them repeats one
page, never loses one.

**Events.** On a step rise, one line per step entered, each under 512
bytes, in `orchestrator/events.jsonl`:
`{"at","kind":"budget_warn"|"budget_downshift","step","spend_micros","budget_micros","pct","usd","billing","message","next"}` (`message` is a short readable line, e.g. `budget 85%: new tickets run on sonnet`)
where `next` says what moves at the next threshold. On `real`, the independent per-tick ceiling check writes t23's `ceiling`
stop and its `kill_switch_tripped` line when a trip is owed, including
re-trips after a lift;
on `notional` it writes no stop, and one `budget_downshift` line with `step:"over"` whose `next` says nothing more moves and spend is not stopped. `append_event` takes
the kind and fields; t23's `kill_switch_tripped` lines keep their shape.

**Launch boundary.** At `downshift` or above, the tick's `start_one` passes
`--model sonnet --budget-cap implementation` to `programme launch`;
`launch` sets `RELAIS_BUDGET_CAP=implementation` in the ticket session's
environment. Below `downshift` it passes nothing (Claude Code's default).
`launch --budget-cap` accepts only `implementation`; any other value is a usage
error, exit 2. `relais run` warns on stderr and ignores an unknown
`RELAIS_BUDGET_CAP`.
Running sessions are never touched. At `downshift_all`, the large event
model (`opus` default) becomes `sonnet` (the small one stays), and
`programme watch --resume` resumes a dead driver with `--model sonnet`.

**Overrides.** Front-matter keys, in a ticket and in a map:
`model_floor = "opus"|"sonnet"|"haiku"` (never below it) and
`budget_downshift = "never"`. A ticket's key beats its map's.
`relais programme check` refuses another value with `<file>:<line>: model_floor "gpt" is not one of opus|sonnet|haiku` and a non-zero exit. A key that
holds a step back passes the floor model explicitly (`--model opus`, no
cap) and logs `budget_downshift_skipped` with the file that held it, once
per ticket per day.

**Escalation under pressure.** `relais run` reads `RELAIS_BUDGET_CAP`
(`implementation`): the routed start tier is clamped to at most that tier
(reason `budget_cap`) using only configured, allowed tiers that satisfy
the task and risk floors. If the selected tier exceeds the cap, choose the
highest eligible tier at or below it; if none exists, block with an explicit
cap/eligibility conflict before dispatch. Preserve the full eligible set
for choosing the ladder's one escalation rung above the capped start.
Test a floor above the cap and an unavailable capped tier; neither may
silently bypass eligibility. A capped run whose escalation attempt also fails prints
`held: budget cap reached; the driver relaunches after 00:00 UTC` (wording from the review; first `held: budget cap; retry after 00:00 UTC`) on stderr only, beside its usual
terminal line, and keeps the run's own exit code (exit 5 means the spending ceiling
was reached, a different state, and is not reused). The cap is parsed at the `cli/run.rs` boundary and passed through
`runner/config.rs`'s `RunConfig` to `runner/preflight.rs`'s `RouteInputs`
at run time, never from a saved plan. `cli/plan.rs` may preview the same
cap, but is not the execution path. The programme
skill's ticket protocol tells the session to report `HELD budget: …`. The
tick raises no model event for a `HELD budget` launch and writes one
`budget_held` line for it; it leaves the ticket until a UTC day after the
launch's, then the frontier starts it again on its branch. At most one such
relaunch: a second `HELD budget` in a row becomes an ordinary `held` event
for the model run to judge.

**Estimates.** A launched session whose transcript could not be imported,
or that has rows of unknown cost, adds an estimate instead of zero: the
median day spend of the other measured sessions of the same ticket type in
the window, else of all measured sessions, else nothing. `spend.json` gains
`estimated: [session ids]` and `estimate_micros`; `complete` stays false
when an estimate was used.

## Phases

- [x] Phase 1 — the budget core: steps, hysteresis state, deployment,
  events, estimates' median: `crates/relais/src/programme/orchestrator.rs`,
  `crates/relais/src/programme/budget.rs`, `crates/relais/src/programme/mod.rs`
- [x] Phase 2 — the tick reads the budget: measure with estimates, step and
  events, stop only on real spend; downshift at launch, model runs and
  driver resume; `held: budget` launches wait a day:
  `crates/relais/src/cli/orchestrator.rs`, `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/src/programme/drive.rs`, `crates/relais/src/cli/programme/watch.rs`,
  `crates/relais/src/cli/programme/launch.rs`, `crates/relais/src/cli/mod.rs`,
  `crates/relais/src/programme/launch.rs`, `crates/relais/src/programme/launch/claude_code.rs`
- [x] Phase 3 — overrides in front matter, validated by `check`:
  `crates/relais/src/programme/parse.rs`, `crates/relais/src/programme/model.rs`
- [x] Phase 4 — capped escalation in `relais run`: `RouteInputs` gains
  `tier_cap: Option<Tier>`. Parse `RELAIS_BUDGET_CAP` in `cli/run.rs`, carry
  it through `RunConfig` to `runner/preflight.rs`, and apply it in runtime
  routing before ladder construction. Update every `RouteInputs` builder.
  Candidate admission validates recipes independently of a deployment's
  temporary cap; do not clamp `candidate.rs::check_ladder`.
  `crates/relais/src/runner/attempt.rs` holds a pure
  `budget_held(capped, attempts)` fn. Files:
  `crates/greenlift-routing/src/route/mod.rs`,
  `crates/relais/src/runner/config.rs`, `crates/relais/src/runner/preflight.rs`,
  `crates/relais/src/runner/attempt.rs`,
  `crates/relais/src/cli/plan.rs`, `crates/relais/src/cli/run.rs`.
  Verify through the runner's fake dispatch boundary that the cap reaches
  the actual first attempt, not only the plan preview.
- [x] Phase 5 — docs: `docs/SPEC.md`, `claude-plugin/skills/programme/SKILL.md`,
  `changes/budget-brownout.md`, `docs/programmes/fleet-orchestrator/t28-budget-brownout.md`

## Decision log

- 2026-12-08 — one measure (ledger notional `cost_micros`) for both
  deployments, because the person's "price-weighted tokens" is exactly a
  token count weighted by price, and a second unit would be a second
  pricing path for the same number.
- 2026-12-08 — deployment from an env var, defaulting from
  `ANTHROPIC_API_KEY`, because t23's ceiling is an env var and machine.toml
  is the person's trust file; a host that bills a key and says nothing
  keeps the hard stop.
- 2026-12-08 — events only on a step rise, because the tick runs every
  60 s and t19 pages each line.

- 2026-12-08 — estimates are grouped as ticket sessions against model
  runs, not by repository: a launch record holds the repository's name, not
  its path, so a per-repository median had nothing to join on.
- 2026-12-08 — a driver resume ignores map overrides: one driver holds
  claims across programmes, so no single map's key can speak for it.
- 2026-12-08 — `relais plan` (the routing preview) passes no cap: it
  previews a person's run, which has no budget cap.
- 2026-12-08 — a budget hold keeps `relais run`'s own exit code and only
  adds the stderr line: callers that branch on the exit code stay right.
- 2026-12-08 — `budget_held` test moved into `runner/tests/budgets.rs`:
  the module-cycles gate allows one trailing test module per file.
- 2026-12-08 — the F2 pilot showed `orchestrator start` printing the
  configured budget after a `--ceiling-micros` lift and no warning for an
  unparsable budget; fixed in e717f7eda (the lift's figure is shown, the
  warning printed, the inferred billing names the variable's state).

- 2026-12-08 — implementation review: `start --ceiling-micros` keeps
  re-measuring the day's step (a person's new figure is the person's
  decision for the day), but now appends a line for each step it enters and
  says the move on stderr, and its write failure is an operational exit.
- 2026-12-08 — implementation review: a torn `budget.json` reads as at
  least `downshift` at the tick too (it first took the measured step,
  which could be `normal`, against the Behaviour's "never resets to
  `normal`"); `start --ceiling-micros` on a torn file sets the step and
  pages nothing, and skips the `over` line on real spend as the tick does.
- 2026-12-08 — implementation review: a budget hold waits from the UTC day
  it was first seen, not the launch's day: the pass sees the report, not
  when the session ran out; Verification reworded.

## Verification

- Phase 1: unit tests: `step_for` at 69.99/70/85/95/100%; hysteresis keeps
  a step on a lower re-measure and resets on a new day; each rise writes
  one line < 512 bytes; `billing` inference from an injected env lookup (no `set_var`; the UTC day is an injected clock); `budget.json` is written atomically.
- Phase 2: with a scratch state dir and a scratch budget, the tick logs
  `budget_warn` at 70%; a drive pass with a fake `Relais` past 85% passes
  `--model sonnet --budget-cap implementation` to `launch` while a running
  launch row is untouched; `notional` at 100% writes no `stop.json`, `real`
  writes one; a `HELD budget` row first seen today is neither an event nor
  ready, one first seen on an earlier day is ready; at 95% the large event model resolves to `sonnet` (small unchanged) and `watch --resume` passes `--model sonnet`, asserted on the fake `Relais` argv.
- Phase 2 (stop path): a same-day lift then more spend trips again while
  the step stays `over`; neither repeats a threshold line.
- Phase 4 (clamp): a floor above the cap blocks with the conflict; the cap
  reaches the routed start tier through `RunConfig`.
- Phase 3: a ticket with `model_floor = "opus"` launches with
  `--model opus` and logs `budget_downshift_skipped` naming the ticket
  file; `check` refuses `model_floor = "gpt"`.
- Phase 4: route with the cap starts at `implementation` even when the
  learner picks `escalation`, keeps one escalation rung; the held-budget
  decision reads true only after the escalation attempt failed.
- Phase 5: piloted: `relais orchestrator` tick on a scratch state dir with
  `RELAIS_ORCHESTRATOR_SPEND` set each way; SPEC section reads the graded
  budget.

### Record (2026-12-08, before the push)

| Check | Input | Expected | Actual |
|---|---|---|---|
| Phase 1 unit | `cargo test -p relais --lib programme::budget` | thresholds, hysteresis, torn record, mode 0600, once-a-day warning, inference, env precedence, events < 512 B, launch choice, floors, median, estimates | all pass |
| Phase 2 tick | `the_tick_warns_once_at_70_percent`, `locally_100_percent_pages_once_and_writes_no_stop`, `on_real_spend_100_percent_stops_and_trips_again_after_a_lift` | one `budget_warn`; notional 100% → `budget_downshift`, no `stop.json`; real → stop, re-trip after a lift | pass |
| Phase 2 drive | `below_85_percent_a_launch_names_no_model`, `past_85_percent_a_launch_runs_on_sonnet_capped_and_a_floor_keeps_opus`, `a_budget_hold_waits_for_a_later_day_then_starts_once_more`; watch `a_driver_resumes_on_sonnet_only_from_95_percent` | argv carries `--model sonnet --budget-cap implementation` past 85%; floor → `--model opus` + `budget_downshift_skipped`; hold waits then relaunches once | pass |
| Phase 3 | parse tests; piloted `relais programme check` on a scratch map with `model_floor = "gpt"` | refused on its line | `t01-a.md:6: model_floor "gpt" is not one of opus\|sonnet\|haiku`; `"opus"` accepted |
| Phase 4 | `a_budget_cap_lowers_the_start_and_keeps_one_escalation`, `a_floor_above_the_budget_cap_blocks`, `a_capped_run_holds_only_once_its_escalation_also_failed`, `the_budget_cap_reads_implementation_and_ignores_anything_else` | start clamped to implementation, one rung kept, floor above cap blocks, hold only after the escalation failed | pass |
| Phase 5 pilot | `relais orchestrator start` on a scratch `RELAIS_STATE_DIR`: no key; `ANTHROPIC_API_KEY` set + `--ceiling-micros 5000000`; `RELAIS_ORCHESTRATOR_SPEND=real`; budget `abc` | notional USD 370; real with the lift's USD 5; explicit source named; warning on `abc` | first pilot (before the fix in e717f7eda) showed USD 25 after a USD 5 lift and no warning; after the review, `budget: normal (USD 370.00 today)` / `  notional spend: ANTHROPIC_API_KEY unset`; `budget: normal (USD 5.00 today)` / `  real spend: ANTHROPIC_API_KEY set`; `RELAIS_ORCHESTRATOR_SPEND=Real` → `real spend: from RELAIS_ORCHESTRATOR_SPEND`; `=bogus` with stderr dropped: stdout clean, exit 0 |
| Phase 5 flag | `relais programme launch … --budget-cap opus` | usage error | exit 2, `possible values: implementation` |
| Gate | pre-commit (fmt, clippy, full cargo test, cycles) on 7cf320649 and e717f7eda | pass | 31 and 30 checks passed; greenspotter-size warns (growth), warn-only |

After the implementation review (round 1):

| Check | Input | Expected | Actual |
|---|---|---|---|
| Cap through `RunConfig` | `a_floor_above_the_budget_cap_blocks_the_run_before_any_model` | `model_unavailable` block, no model call | pass |
| Resume argv | `a_resume_names_the_model_only_when_the_budget_moves_it` | `--model sonnet` only when moved | pass |
| Failed append | `a_failed_append_keeps_the_step_below_until_the_line_is_written` | step stays `normal`; next tick writes `warn`, `downshift` | pass |
| Tick path | tick tests now call `tick_measured`, the path `tick_budget` runs | unchanged results | pass |
| Hold decision (round 2) | `a_capped_run_holds_only_once_its_escalation_also_failed` on `holds_on_budget(cap, Escalation, terminal)` | held only capped + attempted + failed | pass |

Not piloted: a step rise on the live tick (a scratch state has no priced
sessions); the tick tests drive it with a seeded ledger instead.

## Outcome

The orchestrator's ceiling is a graded budget. It warns at 70%; at 85% it
moves new ticket sessions to sonnet, with their runs capped at the
implementation tier; at 95% it moves the driver and the large event model;
at 100% it stops only on billed spend. The local host's budget is USD 370
of priced tokens a day. Overrides, the budget hold with a next-day retry,
and cost estimates are built and tested. All phases shipped in this branch.
Carried, not built: a rate-limit signal; interactive spawns in the spend
(follow-ups f51); a live step rise on the real tick (the tests seed one
instead).

## Implementation review

Implementation review (opus) plus the declared profiles backend, lang:rust,
unix and tui (sonnet), in four rounds on the committed tree.

- Round 1 (tree 1ee0fec2): every reviewer said approve-with-changes.
  - Implementation review raised blockers: the plan record, untested
    claims, doc comments on the wrong items, a flag argument, swallowed
    errors, wildcard matches, an output parameter and placeholder names.
    It also raised reset_step against the step-only-rises rule.
  - Backend: a lost page on a failed append, and tests that bypassed
    `tick_budget`.
  - TUI: wording and width. Unix: the env-var case and the reset error.
  - All fixed in d06233a16.
- Round 2 (tree 96ecd628): rust and backend approved. Implementation
  review and tui approved with changes: the hold decision as one pure
  function with a test of every case, one name, `over` on real spend in
  reset_step, the torn record against the Behaviour, and quotes. Fixed in
  the round-2 commit.
- Round 3 (tree 2d742ff0): implementation review, rust and unix approved.
  Backend and tui approved, with three stderr messages that no longer
  matched the code; fixed in the next commit.
- Round 4 (tree f5d77125): all five approved, with no findings.
- After the rebase onto main (tree 8dd272f7, docs-only merges; range-diff
  identical): implementation review approved. The four profiles ran fresh:
  - unix approved;
  - backend, rust and tui approved with changes, all low and carried as
    follow-ups:
    - the drive's skip and hold memos are marked before a failed
      `events.jsonl` append;
    - `relaunched` stays set until the ticket closes, so a later budget
      hold skips its wait;
    - `spend.json` is written before the lock;
    - the estimate group is a string, not an enum;
    - closure names `o` and `f` in `Resolved::of`;
    - a non-UTF-8 env value reads as unset;
    - step words (`downshift_all`) appear in two stderr lines;
    - the skip line does not name the model it stays on;
    - the bad-budget warning gives no example;
    - long stderr lines.
- Profile round on tree 8dd272f7 (with `Profile:` headers), sonnet:
  - unix and backend approved.
  - tui: approve-with-changes. Deliberate: the torn-file wording, because
    the tick rewrites `budget.json` atomically on its next pass, so there
    is nothing for a person to delete.
  - lang:rust: approve-with-changes. Deliberate: `BudgetCap` stays a
    string, because it has one value, clap validates it, and `relais run`
    parses it once into a `Tier`. The enum is a follow-up.
  - New lows carried:
    - a persistent append failure also holds back the downshift;
    - `start` reads billing from the person's shell;
    - say "stops at 100%" or "never stops" on the billing line;
    - typed spend group, and a typed `budget_downshift` value;
    - `already_cheap` matches model names by substring.
- Carried as low, not changed: the `o` closure name in `Resolved::of`;
  drive and resume read a torn record as downshift silently (the tick's
  line is the notice); the unreadable-file line passes 80 columns once it
  holds a path.
- For the person: `start --ceiling-micros` may lower a step mid-day. That
  is an exception to "a step is undone only by the day changing", recorded
  in the Decision log; the PR raises it.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix,codex body-sha=5eedfbe41161 -->
