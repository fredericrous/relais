---
status: done
branch: prog/follow-ups/f188-rollback-note-names-arm-budget-stops
repos: [relais]
adrs: [ADR-0006]
ticket: relais:follow-ups/f188-rollback-note-names-arm-budget-stops
plan-id: p-01MA14XXA0B263JZXTW528F3GJ
---
# Name the arm's budget stops in the rollback note

## Review panel

👉 **Decide:** none — approve if reading the cause from the transition the engine already writes, and counting it inside the verdict's window, is acceptable.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-5); Codex (gpt-6-astra).
**Changed by review:** the verdict carries an `Ended` value from one read, not a cross-module call; `arm_stop` only on the Unlabelled branch; note wording fixed.
**Verdicts:** round 1: 3 approve-with-changes, 1 approve; round 2: 1 approve-with-changes, 3 approve; Codex approve-with-changes; 6 carried into implementation; words 883 → 1060 (×1.20); remove 0, merge 0.
📄 Full reviews: [2026-12-17-rollback-note-names-arm-budget-stops.reviews.md](2026-12-17-rollback-note-names-arm-budget-stops.reviews.md)

## Picture

```
 live research run ends budget_exhausted
   |
   +-- limit_reached row: detail {limit, suspended_ms}
   v
 arm_budget_stop (cycle.rs, the one reader)
   |        rollback_ended: Some(false) when the arm caused it
   v
 due_rollbacks: Observed { accepted, cost, arm_stop }
   v
 judge_window -> Reason { .., arm_stops: K }
   v
 Rollback::note: "... (K of the R not accepted were the arm's)"
```

The picture shows the cause read from the ledger's `limit_reached` row, the
single reader that classifies it, and the count carried into the note.

## Goal

Follow-up f188 of programme follow-ups, filed from PR #1073. Since #1073 the
typed rollback counts a budget stop the arm caused (the attempt ceiling, or
the work budget with under a minute of host suspend) as not accepted, with
its spend. The rollback note does not say how many of the counted runs were
such stops, so a reader cannot tell a recipe that fails its checks from one
that runs out of budget. This plan adds that count to the note.

No change to which runs count, to the verdict, to the ledger or to ADR-0006.

## Behaviour

| Live research run ended | Today's note | After |
| --- | --- | --- |
| counted runs include 6 arm budget stops of 15 not accepted | `N of M live runs were accepted without escalation (...); ...` | `N of M live runs were accepted without escalation (6 of the 15 not accepted were budget stops the arm caused); the Wilson ...` |
| no arm budget stop among the counted runs | as today | `(0 of the R not accepted were budget stops the arm caused)` |
| cost reason | `over M live runs it cost ...` | `over M live runs (k of them budget stops the arm caused) it cost ...` |

The `0 of the R` clause stays: it says the recipe's own runs failed. The
note's last clause, the `relais recipe rollback` command, stays last.

## Non-goals

- `routed_outcome`, `rollback_ended`'s verdicts and `due_rollbacks`' choice of
  runs do not change: the same runs count, with the same accepted flags.
- The Sonnet baseline keeps its budget stops unknown (`BudgetRule::Grandfathered`).
- No ADR amendment, no ledger change, no release.

## Phases

- [x] Phase 1: the count, carried by the verdict into the note (one PR).
  Files: `crates/greenlift-routing/src/learn/cycle.rs`,
  `crates/greenlift-routing/src/learn/typed_rollback.rs`,
  `changes/rollback-note-names-arm-budget-stops.md`.

1. **One reader of the arm's stop.** In `cycle.rs`, beside `rollback_ended`,
   add `pub fn arm_budget_stop(ledger, run, rule) -> Result<bool, LedgerError>`:
   `true` only when `routed_outcome` is `Unlabelled`, `rule` is `ByCause`,
   the run's status is `BudgetExhausted`, and the last `limit_reached`
   transition into `budget_exhausted` parses (via `budget_cause_of`) to a
   cause with `is_arms()`. `rollback_ended`'s `Unlabelled` branch calls it and
   returns `Some(false)` when it is true, `None` otherwise: the same answers
   as today, now from one function. A `NotAccepted` or `Regressed` run is
   never an arm stop, even in `BudgetExhausted` status.
2. **The run carries the flag, from the one reader.** `due_rollbacks` has no
   path to `cycle.rs`, and it only gets the injected `ended` closure. So
   `Verdict` returns `Option<Ended { accepted, arm_stop }>` instead of
   `Option<bool>`: `rollback_ended` fills `arm_stop` from `arm_budget_stop` in
   the same ledger read, and `due_rollbacks`' `observe` copies both fields
   into `Observed { accepted, cost_micros, arm_stop }`. `typed_rollback.rs`
   never imports `cycle`. The Sonnet baseline's runs (read `Grandfathered`)
   and every accepted run stay `false`. The test call sites that build an
   `Observed` or a stub `ended` closure (`typed_rollback.rs` tests, and the
   three `cycle.rs` call sites) take the new fields.
3. **The verdict counts it.** `Reason::LowAcceptance` and
   `Reason::CostNotBelowSonnet` gain `arm_stops: usize`: the number of
   `arm_stop` runs in the window `judge_window` judges. The window is the
   counted runs, so the count is among them.
4. **The note says it.** `Display` for `Reason` appends the count:
   - LowAcceptance: `... accepted without escalation (K of the R not accepted
     were budget stops the arm caused); the Wilson 95% lower bound ... is below ...`
     where R = runs - accepted, and the wording is fixed (the same string
     for K = 0 and K > 0);
   - CostNotBelowSonnet: `over M live runs (K of them budget stops the arm
     caused) it cost ...`.
   The note is `Rollback::note`, which already embeds `Reason`'s display.
5. **Fragment.** `changes/rollback-note-names-arm-budget-stops.md`, one plain
   sentence: the rollback note now counts the budget stops the arm caused.

## Verification

| Check | Input | Expected |
| --- | --- | --- |
| Count reaches the note | `typed_rollback` test with a stub `ended`: 20 runs, 5 accepted, 15 not accepted of which 6 are `arm_stop` | `Reason::LowAcceptance { arm_stops: 6, .. }`; the note contains `(6 of the 15 not accepted were budget stops the arm caused)` and still ends with the `relais recipe rollback` command text |
| Non-arm stops count zero, cost reason | same fixture with admission stops; the existing cost fixture plus one arm stop | `arm_stops: 0` and `(0 of the 15 ...)`; the cost note carries the same K as the low-acceptance note |
| End to end, mixed ledger | `cycle.rs` world: `attempts`, `wall_clock` at 60000 and at 59999 `suspended_ms`, an admission stop, a `Grandfathered` attempts stop, one accepted run; a labelled NotAccepted run in `budget_exhausted` | `arm_stops` is 2; the others give `arm_stop: false`; `rollback_ended` answers as before |
| Wording and shape | repo-wide grep for the old strings; the 20-run note | no stale match; the note is one line and ends with the command |
| Verdict unchanged | existing rollback tests in `typed_rollback.rs` and `cycle.rs` | green, same rollbacks and reasons apart from the new field |
| Gate | `cargo test -p greenlift-routing`, `cargo clippy -p greenlift-routing --all-targets -- -D warnings`, `cargo fmt --check` | green |

## Observed

Run on the tree the implementation review last passed, `d49c88cb`
(commits `0a63bbbcb` and `f92e68146`), 2026-12-17.

| Check | Actual |
| --- | --- |
| Count reaches the note | `the_note_counts_the_arm_stops_among_the_counted_runs`: `arm_stops: 6`; the note contains `(6 of the 15 not accepted were budget stops the arm caused)` |
| Non-arm stops count zero, cost reason | `a_window_without_an_arm_stop_says_zero`: `(0 of the 15 ...)`. `the_cost_reason_counts_its_window_arm_stops`: `arm_stops: 1`, `(1 of them budget stops ...)`. The cost K is its own window's count, not the low-acceptance K: the two reasons judge different windows |
| End to end, mixed ledger | `the_note_names_the_arm_stops_and_a_later_run_does_not_change_it` (cycle.rs): 10 accepted and 10 attempts stops give `(10 of the 10 ...)`, the note ends `relais.toml`, and 10 further attempts stops leave the reason equal. `rollback_ended_reads_the_arm_stop_by_its_cause`: attempts and 59999 ms give `ArmBudgetStop`; 60000 ms, admission and no cause give `None`; a Grandfathered attempts stop gives `None` |
| Labelled run not an arm stop | not tested. Deliberate: `arm_budget_stop` runs only on the Unlabelled branch by code reading (cycle.rs `rollback_ended`), and no fixture builds a labelled NotAccepted run in `budget_exhausted` |
| Wording and shape | repo-wide grep for `live runs it cost` and `accepted without escalation (`: no stale consumer outside the note text. The note's format string has no newline, and the command clause is last, by reading `Rollback::note` |
| Verdict unchanged | `cargo test -p greenlift-routing`: green, existing rollback tests unchanged in their verdicts |
| Gate | `cargo test -p greenlift-routing` green; `cargo clippy -p greenlift-routing --all-targets -- -D warnings` green; `cargo fmt --check -p greenlift-routing` green |

Corrections, written here so the reviewed body keeps its sha:

- The picture's arrow reads `Ended::ArmBudgetStop`, not `Ended { accepted, arm_stop }`.
- Step 1: `arm_budget_stop` is private to `cycle.rs`, and its caller checks `Unlabelled`. Step 2: `Verdict` returns `Option<Ended>`, an enum of `Accepted`, `NotAccepted` and `ArmBudgetStop`, with `Observed` holding the value rather than two flags.
- The cost row's `k` is `K`.

## Implementation review

- implementation-review (opus): approve-with-changes on `0a63bbbcb` (one blocking: two booleans could say accepted and arm stop; one high: the mixed-ledger test; plan text). Fixed by the enum (`f92e68146`). Delta on `d49c88cb`: approve-with-changes, plan text fixed here, the labelled-run gap named deliberate. Tokens 72k, 48 s; delta 43k, 83 s.
- code-review-backend (sonnet): approve-with-changes (the arm-stop flag had no direct test; two flags). Fixed. Delta approve. Tokens 35k, 22 s; delta 19k, 9 s.
- code-review-language, lang:rust (sonnet): approve-with-changes (two flags; `pub` fields undocumented; `runs - accepted` could underflow on a hand-built Reason; tests discarded the flag). Fixed: `saturating_sub`, docs, whole-value asserts. Delta approve. Tokens 28k, 13 s; delta 20k, 9 s.
- Deliberate: the labelled NotAccepted run in `budget_exhausted` is covered by reading, not a test (see Observed).
- Not from this change: greenspotter-size warns on `cycle_body` (131 lines on origin/main) and on the file's growth. Warn only; the commit passed.

## Code review

- relais: backend, lang:rust (unix and tui left out: no flag, exit code or output format changes; the learn note's text gains a count, its shape stays)

## Decision log

- **D1. Count from the same reader.** `arm_budget_stop` is the single
  reader of the arm's stop; the rollback verdict and the count both call it,
  so they cannot disagree about which runs are arm stops.
- **D2. Count within the judged window.** The count is taken over the runs
  the verdict judged, not over every live run, so the note describes the
  evidence the verdict used.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix,codex body-sha=dcd11f4dd657 -->
