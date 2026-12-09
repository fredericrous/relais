---
status: done
branch: prog/fleet-orchestrator/t34-budget-follows-subscription-windows
repos: [relais]
adrs: [ADR-0097]
ticket: relais:fleet-orchestrator/t34-budget-follows-subscription-windows
plan-id: p-01M9D587VGAE0YTP2MKMT6DDYF
---
# The notional budget follows the subscription windows

## Review panel

👉 **Decide:** none — approve if a 5-hour window (USD 102) and a paced week (USD 5026) replace the notional UTC-day budget.
📍 relais · 3 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** window bound without the 00:00 floor; `budget_lift` on a fall, deduplicated; start lines split, fresh measure past 10 min.
**Verdicts:** 4 approve-with-changes twice, codex approve-with-changes (1 high rejected); 14 carried; words 1084 → 1472 (×1.36, highs and corrections); remove 0, merge 0.
📄 Full reviews: [2026-12-09-budget-follows-subscription-windows.reviews.md](2026-12-09-budget-follows-subscription-windows.reviews.md)

## Picture

```
tick (watch, every 60 s), notional spend only
  measure once: import the sessions, then two sums
    day    = priced spend since 00:00 UTC (t28, t33)
    window = priced spend since now - 5 h
             (same sessions, own bound: now - 5 h; resumed: stamp, no 00:00 floor)
  budget.json days{}: each UTC day's last total (8 days)
  week = Monday 00:00 UTC .. next Monday
    before = sum(days{} this week, before today)
    share  = max(0, week - before) / days left (today
             included), frozen for the day; a lift
             (start --ceiling-micros) replaces it that day
  day_step    = step_for(day, share), rises within a day
  window_step = step_for(window, 5 h budget), no ratchet:
                falls as spend rolls off
  step        = max(day_step, window_step)
                -> drive pass, resume, event model
  events on each step entered; a window step re-entered
  within 5 h of its own page applies silently
real spend: t28 unchanged (UTC-day budget, trip at 100%)
```

The tick takes two sums from one import, paces the week across its days,
and applies the larger of the window's and the day's steps.

## Goal

On a subscription host the brownout reads the limits the subscription
really has: a rolling 5-hour window and a weekly allowance. A heavy morning
downshifts inside its window and lifts as the window rolls past it; a week
spent fast is paced so its allowance lasts to the next Monday. Real spend
keeps t28's UTC-day budget.

## Non-goals

- No stop on notional spend: 100% stays a line, as in t28. No rate-limit
  signal is read (none exists in the tick; see Decision log).
- No change to what is measured (launched, run and resumed sessions, t33);
  interactive spawns stay out (follow-ups f51).
- The weekly anchor is not learnt: Monday 00:00 UTC, stated.
- `held: budget cap reached; the driver relaunches after 00:00 UTC` wording
  and the budget-hold relaunch day are left as they are (a follow-up).

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- Env: `RELAIS_ORCHESTRATOR_WINDOW_BUDGET_MICROS` (default USD 102,
  `102_000_000`) and `RELAIS_ORCHESTRATOR_WEEKLY_BUDGET_MICROS` (default USD
  5,026, `5_026_000_000`). An unparsable, zero or negative value is a warning, printed once a
  UTC day, and the default (t28's parser accepts 0; these two do not, as a zero budget divides by zero).
- On notional, `RELAIS_ORCHESTRATOR_DAILY_BUDGET_MICROS` and t23's
  `..._DAILY_CEILING_MICROS` are not read; when set, one stderr warning a day reads
  `RELAIS_ORCHESTRATOR_DAILY_BUDGET_MICROS is ignored on notional spend; set
  RELAIS_ORCHESTRATOR_WINDOW_BUDGET_MICROS or ..._WEEKLY_BUDGET_MICROS`. On real
  nothing changes.
- The tick: `measure` imports once and returns the day's total and the
  5-hour total (`spend.json` gains `window_micros`, `#[serde(default)]`).
  On notional it then computes the week's pace from `budget.json`'s `days`,
  `day_step` (ratcheted within the UTC day from the stored `day_step`, never from `step`, against the share or a lift's ceiling), `window_step` (fresh each tick) and `step` = the larger.
- Events: one `budget_warn` / `budget_downshift` line per step entered, as
  t28, with a `window` key: `5h` or `week` (the cause of the step in force;
  `day` on real). The `message` names it: `5-hour window 87% (USD 89 of 102): downshift; new
  tickets run on sonnet`, `weekly pace 72% of today's share (USD 598 of 830): warn`.
  Step names are the exact ones the state uses. A step that falls (the window
  rolled) writes one `budget_lift` event (information only), message
  `5-hour window rolled: downshift -> warn`, and the same line on stderr,
  prefixed `relais:`, only when the step changes. A window step re-entered at or below the highest window
  step paged in the last 5 hours enters silently.
- `budget.json` is written atomically (temp file, then rename), and `start --ceiling-micros` re-reads it before it writes. Fields: `{day, step, warned}` plus `#[serde(default)]` `day_step`,
  `window_step`, `at`, `days`, `window_paged {step, at}`. Old records read as
  before (day_step = step). `days` keeps 8 days. An older binary that rewrites the file drops `days`, so the week restarts at 0 (generous, no data loss that matters). Readers (`current_step`): today's record →
  `step`; an earlier day's record written within 5 hours → its
  `window_step`, so a window raised at 23:00 survives midnight; else
  `normal`; unreadable record or unparsable `at` → `downshift`, as t28.
- `relais orchestrator start` prints, on notional:
  ```
  budget: <step> (notional), set by the <5-hour window|week pace>
    lifts by HH:MMZ at the latest if no new spend   (5-hour window)
    5-hour window: USD 41.20 of 102.00 (40%)
    week from 2026-12-07: USD 875.09 of 5026.00 spent before today
    today's share: USD 830.18 (5 days left)
    today: USD 93.04 (11% of share)
    notional spend: ANTHROPIC_API_KEY unset
  ```
  On real the t28 lines stay. `start` reuses the tick's `spend.json` only
  when it was measured under 10 minutes ago; else it measures now.
  `start --ceiling-micros` on notional replaces
  today's share and re-measures the step against it and the window.
  Precedence, stated once: flag, then environment, then default. The flag
  lifts only the day share; a window step still holds, and `start` says so.
- Sizes, p90 nearest rank, every imported session (interactive included,
  so an upper bound on the tick's own spend, as t28), checked against the
  429s in the transcripts:
  - 5 hours: the trailing 5-hour sum at each hour with rows over t28's
    range (2026-11-24..12-08), 201 samples, p90 USD 102.22 → 102. The five
    "exceed your account's rate limit" onsets (11-17..11-26) came at 5-hour
    sums of USD 38, 90, 109, 115 and 277 (median 109); the whole history's
    p90 (USD 232.64) sits above most of them, so it would downshift too late.
  - week: the ISO weeks 2026-09-21..2026-11-29 (10 full weeks; the week of
    11-30 has the 12-02..12-05 import gap), 9th of 10 sorted: USD 5026.27 →
    5026. No 429 names a weekly limit, and 429s came at week-to-date sums
    from USD 810 to 4369, so no week figure is seen; the pace binds only
    after days of near-full windows. Recipes in the Resolution.

## Phases

- [x] Phase 1 — pure windows in `crates/relais/src/programme/budget.rs`: env, `Windows`, `week_pace`, `advance_notional`, the state fields, `current_step` with `now`, event `window` key; unit tests for the roll-off, the pacing, the midnight carry, the silent re-entry, a spent week, old records, and real unchanged.
- [x] Phase 2 — the tick and `start` in `crates/relais/src/cli/orchestrator.rs` and `crates/relais/src/cli/orchestrator/resumed.rs` (`measure` returns both sums; resumed bounds clamp to a floor), `crates/relais/src/programme/orchestrator.rs` (`Spend.window_micros`), `crates/relais/src/cli/programme/drive.rs` (reader); `now` is passed into `measure`, `measured_sessions` and `resumed_sessions`; tests for the window bounds (01:00 UTC, session launched 22:00 the day before) and the unchanged day sum; a named integration test in `crates/relais/tests/programme_watch.rs`.
- [x] Phase 3 — docs: `docs/SPEC.md` (deployment and steps paragraphs), `changes/t34-budget-follows-subscription-windows.md`, ticket Resolution `docs/programmes/fleet-orchestrator/t34-budget-follows-subscription-windows.md`, `AGENTS.md` if `amont agents-md` changes it.

## Decision log

- 2026-12-09 — The week is anchored Monday 00:00 UTC, because Anthropic
  publishes no anchor; a wrong anchor only shifts which days share the pace.
- 2026-12-09 — Week spend before today comes from day totals the tick
  records in `budget.json`, not from a 7-day ledger sum, because launch
  records and the session sets reach back only 2 days. Until the tick has
  recorded a week, the missing days count 0 (a generous first week).
- 2026-12-09 — The 5-hour step has no ratchet (the ticket: undone when the
  window rolls past the spend), and its pages are deduplicated within 5 hours
  instead, so a sum hovering at a threshold pages once.
- 2026-12-09 — The 5-hour size is t28's range p90 (USD 102), not the whole
  history's (USD 233), because the account-wide 429 onsets sit at a median
  5-hour sum of USD 109.
- 2026-12-09 — Review round 1 grew the body ×1.31; the medium findings past
  ×1.25 were applied without the person (programme drive, ADR-0080).
- 2026-12-09 — Implementation: `start`'s header is `budget: <step>, set by
  the 5-hour window|the week's pace`, with the step's meaning on the next
  line and `notional spend:` on the last, because the plan's one-line header
  ran to 91 columns (the 80-column test caught it).
- 2026-12-09 — Implementation: carried review points done: `budget_lift`
  deduplicated per step pair within 5 hours; `start` reuses `spend.json` by
  its own `at` under 10 minutes and with `window_micros`, else measures;
  `--ceiling-micros` always measures; an unread spend keeps the stored
  window step and day total; `record_day` never lowers today.
- 2026-12-09 — No rate-limit signal is read: none exists in the tick or the
  ledger; the transcript search is recorded in the Resolution.

## Verification

- `cargo test -p relais budget` and the orchestrator tests, each with fixed `now`:
  - roll-off: window spend 90 USD at 10:00 gives downshift; at 15:01, with the spend rolled off, gives normal (one `budget_lift` event).
  - pacing: week 5026, before today 875.09, 5 days left gives share 830.18.
  - midnight carry: a record from 23:00 with window_step downshift, read at 00:30, gives downshift; read at 04:01 gives normal.
  - silent re-entry: warn re-entered 2 h after its page gives no event.
  - spent week: before >= week gives share 0 and no division error.
  - real: unchanged t28 output.
- Piloted: `relais orchestrator start` built from the branch, with a temp state dir holding a spend.json of window 41.20 USD and day 93.04 USD, prints `5-hour window: USD 41.20 of 102.00 (40%)` and `today: USD 93.04 (11% of share)`; the printed percentages are compared with the fixture.
- A test that every line `start` prints, notional and real, is at most 80 columns.
- `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

### Record (2026-12-09, before the push)

| Check | Input | Expected | Actual |
|---|---|---|---|
| budget unit tests | `cargo test -p relais --lib programme::budget` | roll-off, ratchet, silent re-entry, midnight carry, pace, spent week, 8 days, torn record, t28 record, messages pass | 27 passed |
| CLI tests | `cargo test -p relais --bin relais orchestrator` | window across midnight, roll-off with one lift, week pace, reuse under 10 min, unread spend keeps window and day, 80 columns, real unchanged | 20 passed |
| integration | `cargo test -p relais --test programme_watch` | a window carried past midnight lifts once when measured; downshift_all moves runs | 28 passed |
| gate | pre-commit on each commit (clippy -D warnings, fmt, cargo test) | green | 32, 31 and 31 checks passed |
| pilot, notional | temp `RELAIS_STATE_DIR`; `spend.json` day 93.04, window 41.20, `at` now; `budget.json` step warn, window_step warn, cause 5h, days 12-07 500.00 and 12-08 375.09 | the plan's lines | `budget: warn, set by the 5-hour window` / `warning, at 70%` / `lifts by 15:43Z at the latest if no new spend` / `measured 10:43Z (0 min ago)` / `5-hour window: USD 41.20 of 102.00 (40%)` / `week from 2026-12-07: USD 875.09 of 5026.00 spent before today` / `today's share: USD 830.18 (5 days left)` / `today: USD 93.04 (11% of share)` / `notional spend: ANTHROPIC_API_KEY unset`; every line ≤ 64 columns |
| pilot, warnings | same, `DAILY_BUDGET_MICROS=5`, `WINDOW_BUDGET_MICROS=0` | one ignored-variable and one not-positive warning, default kept | both printed on stderr; window USD 102.00 |
| pilot, real | `RELAIS_ORCHESTRATOR_SPEND=real` | t28's lines | `budget: warning, at 70% (USD 25.00 today)` / `real spend: from RELAIS_ORCHESTRATOR_SPEND` |


## Implementation review
- Round 1: implementation-review, backend, lang:rust, unix and tui all approve-with-changes; fixed: exhaustive matches, flag args split, absent-spend reset, help text, notices over 80 columns, clones.
- Round 2 (delta, tree 8800cd05): implementation-review approve, tui approve; backend, rust and unix approved round 1's delta and carry.
- Deliberate: `Option<Windows>` as the notional sentinel, String timestamps, `record_day` never lowers a day, plain `start` measures when the record is stale.
- Carried lows: the unreadable-record wording and the help-text length (tui); a `LiftWhy` enum (rust).
- Candidates: 4, all fine (stdout status lines; guarded `Option` matches).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix,codex body-sha=ac7421d5b1bd -->
