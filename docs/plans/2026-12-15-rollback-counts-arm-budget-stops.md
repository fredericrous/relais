---
status: done
branch: prog/blue-factory/t33-rollback-counts-arm-budget-stops
repos: [relais]
adrs: [ADR-0006]
ticket: blue-factory:blue-factory/t33-rollback-counts-arm-budget-stops
plan-id: p-01M9VYZY8M3ZAJ1801B6Q2872F
---
# Count the arm's budget stops in the typed rollback

## Review panel

👉 **Decide:** none — approve if reading the cause from the transition the engine already writes, not a new column, is acceptable.
📍 relais · 1 phase · 1 release · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-5), codex.
**Changed by review:** Sonnet baseline keeps budget stops unknown (Codex); exhaustive round-trip test with RepairFloor; worktree_retired fixture.
**Verdicts:** 3 approve-with-changes, 1 approve twice; Codex 1 high applied; 9 carried; words 1548 → 1816 (×1.17); remove 0, merge 0.
📄 Full reviews: [2026-12-15-rollback-counts-arm-budget-stops.reviews.md](2026-12-15-rollback-counts-arm-budget-stops.reviews.md)

## Picture

```
 live run ends budget_exhausted
   |
   +-- transitions row, reason=limit_reached (written today):
   |     detail_json {limit, suspended_ms, cause}
   v
 route::budget_cause_of(detail) -> Option<BudgetCause>   (greenlift-routing)
   |                                    |
   |  live_trial::budget_outcome <------+-- BudgetCause::is_arms()
   |
 typed_rollback::due_rollbacks: budget_rule_of_recipe(ledger, recipe)
   -> Verdict(.., rule) -> rollback_ended
   v
 cycle::rollback_ended(ledger, run, rule)
   Accepted / NotAccepted / Regressed -> as today
   Unlabelled + budget_exhausted:
     ByCause and cause.is_arms()   -> Some(false): counts, spend counts
     else, or no stored cause      -> None: unknown, excluded
```

The picture shows where the cause comes from (the transition the engine
already writes), the one place the cause rule lives, and the closure that
now reads it.

## Goal

G2 of the blue-factory programme: "every Green Harness release declares its
beacons and a central query reports each as not installed, loaded never
fired, fired or stale; an unmet expectation opens a ticket-vision ticket."
This ticket serves it through the cost and acceptance evidence the factory's
promotions rest on: a promoted typed research recipe must be judged after
promotion by the same bar its gate applied before it.

Today the typed rollback (ADR-0006 §3) treats every `budget_exhausted` live
run as unknown: `routed_outcome` maps the run to `Unlabelled` and the cycle's
`ended` closure turns that into `None`. A run that hit its own attempt
ceiling, or used up its work budget with no host suspend, was not accepted;
dropping it raises the Wilson bound, and because `Observed` is built only for
runs with a verdict, its spend never reaches the cost per accepted task.
The gate (ADR-0006 §1) already counts those same stops as rejected for a
revision trialled from `TYPED_GATE_BUDGET_CAUSE_FROM`.

After this change, a live run of a promoted typed research recipe that ended
`budget_exhausted` by the arm's own cause counts as not accepted, and its
spend counts. Every other budget stop (spend, admission, total, repair floor,
work lost to a host suspend of a minute or more) stays unknown, as does a
budget stop with no stored cause.

## Non-goals

- `routed_outcome` and `dataset::state_labelling` do not change: the learned
  artifact's rollback (`active_artifact_check`) and training read them, and a
  training label still needs a tested reasoning outcome.
- ADR-0006 §1's rule for a `work` stop with a minute or more of suspend is
  kept as t30 leaves it (t30's open follow-up decides whether to gate it off
  on a sleep-counting clock).
- No release: the driver cuts it, before the first `relais recipe promote` of
  a typed research recipe.
- No ledger migration (see the Decision log, D1).

## Code review

- relais: backend, lang:rust (unix and tui left out: no flag, exit code or output format changes; only the data feeding an existing rollback verdict changes, and the learn note's text is unchanged)

## Behaviour

| Live research run ended | Budget rule of the recipe | Today | After |
| --- | --- | --- | --- |
| `budget_exhausted`, `attempts` | ByCause | unknown | not accepted, spend counts |
| `budget_exhausted`, `wall_clock`, `suspended_ms` < 60000 | ByCause | unknown | not accepted, spend counts |
| `budget_exhausted`, `wall_clock`, `suspended_ms` >= 60000 | ByCause | unknown | unknown |
| `budget_exhausted`, `wall_clock` with no `suspended_ms` | any | unknown | unknown |
| `budget_exhausted`, `spend` / `admission` / `total` / repair floor | any | unknown | unknown |
| `budget_exhausted`, any cause | Grandfathered | unknown | unknown |
| `budget_exhausted`, no `limit_reached` transition | any | unknown | unknown |
| accepted, failed, needs review, regressed | any | as today | as today |

The implementation-tier runs the rule reads for the Sonnet median keep
today's reading: their budget stops stay unknown. Counting them would let a
drawn Sonnet budget stop reach the drawn arm's 5 observed runs and switch
the baseline from history to the drawn arm, which can change the median or,
with no accepted drawn run, drop the cost comparison (Codex, round 3).

## Phases

- [x] Phase 1: one cause rule, read from the ledger, in the rollback (one
  PR). Files: `crates/greenlift-routing/src/route/candidate.rs`, `crates/greenlift-routing/src/route/mod.rs`, `crates/relais/src/runner/machine.rs`, `crates/relais/src/runner/live_trial.rs`, `crates/greenlift-routing/src/learn/cycle.rs`, `crates/greenlift-routing/src/learn/typed_rollback.rs`, `.adr/records/0006-a-change-runs-below-implementation-only-on-evidence.md`, `changes/rollback-counts-arm-budget-stops.md`. Steps:

1. **Move the rule down.** In `crates/greenlift-routing/src/route/candidate.rs`
   (beside `BudgetRule`, re-exported from `route`):
   - `BudgetCause` and `SUSPEND_THRESHOLD_MS` move here from
     `crates/relais/src/runner/machine.rs`, which re-exports them
     (`pub use`), so its call sites keep their paths;
   - `BudgetCause::is_arms(self) -> bool`, an exhaustive match: `Attempts`
     and `Work { suspended_ms < SUSPEND_THRESHOLD_MS }` are the arm's, every
     other cause is not;
   - `budget_cause_of(detail: &serde_json::Value) -> Option<BudgetCause>`,
     the exact reader of the `limit_reached` evidence `machine::decide`
     writes: `attempts`, `wall_clock` with a `suspended_ms` that parses as u64 (absent, negative or non-integer: `None`),
     `spend`, `admission`, `total`, and `total` with
     `cause = "repair_floor_exceeds_total"` as `RepairFloor`; anything else
     `None`;
   - (`greenlift-routing` already depends on `serde_json`: no new dependency)
   - `budget_rule_of_recipe(ledger, recipe_id)` moves here from
     `runner/live_trial.rs`, which calls it.
2. **The trial uses it.** `live_trial::budget_outcome` becomes
   `(Grandfathered, _) => Errored; (ByCause, c) if c.is_arms() => Rejected;
   (ByCause, _) => Errored`. Its existing table test is unchanged and must
   stay green.
3. **Round trip.** A test in `machine.rs`: for every `Limit` variant (one built per variant, `RepairFloor` included, through an exhaustive `match` so a new variant fails to compile),
   `budget_cause_of(&decide(.., LimitReached(limit)).detail)` is
   `Some(limit.cause())`. A change to the evidence's keys fails it.
4. **The rollback reads it.** In `crates/greenlift-routing/src/learn/cycle.rs`,
   a public `rollback_ended(ledger, run, rule) -> Result<Option<bool>, LedgerError>` (the closure's own error type; `budget_rule_of_recipe` returns or maps to `LedgerError`)
   replaces the inline closure: `routed_outcome` first (Accepted `Some(true)`,
   NotAccepted or Regressed `Some(false)`); on `Unlabelled`, when the run's
   state is `BudgetExhausted`, the rule is `ByCause` and the run's last
   `limit_reached` transition into `budget_exhausted` parses to a cause that
   `is_arms()`, `Some(false)`; else `None`. The test at the end of
   `cycle.rs` that copies the closure calls this function instead.
5. **The recipe's rule reaches it.** `typed_rollback::Verdict` takes the
   recipe's `BudgetRule` as a second argument; `due_rollbacks` reads it once
   per promoted spec with `budget_rule_of_recipe(ledger, &recipe_id)` and
   passes it for every research run it observes for that spec, and
   `Grandfathered` for the Sonnet baseline's runs (D4). The fixture `ended` in
   `typed_rollback.rs` takes and ignores it.
6. **ADR-0006 §3**, amended in place with a dated note: "an infrastructure
   stop is unknown and excluded; a budget stop the arm caused (the attempt
   ceiling, or the work budget with no host suspend of a minute or more, as
   §1 settles it) is not accepted and its spend counts, for a revision §1
   settles by cause; a budget stop with no recorded cause stays unknown".
7. **Release note**: `changes/rollback-counts-arm-budget-stops.md`. It opens with one plain sentence on the behaviour change and names the two causes counted (the attempt ceiling, and the work budget with a host suspend under a minute), in lines of 80 columns or fewer.

## Verification

| Check | Input | Expected |
| --- | --- | --- |
| Attempts stop moves both prongs | cycle.rs: 20 research runs of `ui` under the typed policy, a mix whose verdict passes with the budget stops excluded; then the same mix where N of the excluded runs carry an `attempts` `limit_reached` transition and a cost | without the transitions: no rollback; with them: the runs count, the Wilson bound falls (LowAcceptance) and, in a second fixture with high acceptance, the cost per accepted task rises past the Sonnet median (CostNotBelowSonnet) |
| Admission stop moves neither | same fixture, the stops carry `admission` | no rollback, same as excluded |
| Work stop with suspend at or above the threshold moves neither | `wall_clock`, `suspended_ms = 60000` | no rollback; `59999` counts as the arm's |
| No stored cause stays unknown | `budget_exhausted` with a `test` transition only, and `wall_clock` without `suspended_ms` | `rollback_ended` is `None`; and an `attempts` `limit_reached` row followed by a later `worktree_retired` `budget_exhausted`->`budget_exhausted` row still gives `Some(false)` |
| Grandfathered revision | a trial row for the recipe before `TYPED_GATE_BUDGET_CAUSE_FROM`, `attempts` stop | `None` |
| Evidence round trip | every `Limit` through `decide` | `budget_cause_of` gives `limit.cause()` |
| The trial rule is unchanged | `live_trial` budget table test | green, untouched |
| Whole gate | `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check` | green |
| Rollback note readable | render the learn note for an attempts-driven rollback at 80 columns, no colour | names the reason, the count of arm budget stops in the sample, and the next command; if it does not, add that clause to the note text |
| Live ledger reading | `rollback_ended` read-only over the live ledger's `budget_exhausted` runs (a throwaway test binary or `sqlite3 -readonly 'file:<path>?immutable=1'` (or a copy made with `.backup`, never a bare `cp` of a WAL database), counting by `limit`; the ledger's checksum is the same before and after) | every `attempts` row and every `wall_clock` row with `suspended_ms` under a minute maps to the arm's; `wall_clock` rows without `suspended_ms` and `total` rows map to unknown; the report gives the count of each |

## Observed

Run before the push, 2026-12-15, on the tree reviewed below.

| Check | Actual |
| --- | --- |
| Attempts stop moves both prongs | `cargo test -p greenlift-routing --lib rollback`: 21 passed; the attempts fixture rolls back on LowAcceptance, and the cost fixture on CostNotBelowSonnet (median 110) |
| Admission stop moves neither | same run: no rollback for `admission` in both fixtures |
| Work stop at the threshold | same run: `suspended_ms = 60000` no rollback; `59999` counts, and its cost reason is asserted |
| No stored cause stays unknown | same run: `None` for a `test`-only transition and for `wall_clock` without `suspended_ms`; `Some(false)` with a later `worktree_retired` row |
| Grandfathered revision | same run: `None` |
| Sonnet baseline keeps budget stops unknown | same run: four accepted drawn runs plus one drawn `attempts` stop leave the median on history |
| Evidence round trip | `cargo test -p relais --lib runner::`: 588 passed, 1 ignored, including `a_limit_reads_back_from_its_detail_as_its_own_cause` |
| The trial rule is unchanged | same run: the `live_trial` budget table test passes; its body is unchanged (an import moved) |
| Whole gate | clippy (both crates) and fmt pass at each commit's gate; the full `cargo test --workspace` is left to CI (the pre-commit test gate is skipped in this repository's mode) |
| Rollback note readable | the note still reads `N of M live runs were accepted without escalation`; it does not name the arm's budget stops. Not changed here (panel decision, round 2); filed as a follow-up in the relais inbox (2026-12-15, session 55fb7a24) for the driver to make a ticket |
| Live ledger reading | `.backup` copy of `~/.local/state/relais/ledger.sqlite`, checksum `895b92596e46838c` before and after: `attempts` 3 arm's; `wall_clock` with `suspended_ms` under a minute 5 arm's; `wall_clock` without `suspended_ms` 72 unknown (all before 2026-11-21); `total` 7 unknown; no `wall_clock` row at a minute or more |

## Implementation review

- implementation-review (opus): approve-with-changes, then a delta on each fix; fixed: exhaustive rule match, module doc, round-trip comment, `counters`/`decision` names; deliberate: note count (panel decision, follow-up filed).
- code-review backend (sonnet): approve after the delta; fixed: cost reason asserted for `59999`; rejected: the cost comment is right (3 stops plus 17 accepted in the window, 2000 over 17).
- code-review lang:rust (sonnet): approve after the delta; fixed: `State` import, `is_arms` doc; deliberate: re-exports keep the old paths (plan step 1), `work_stop_raw` writes a negative value.
- Relais: implementation by run-662a492b4af2c-1cbc (timed out, candidate kept), verified by run-662a5737f3fd9-d433 (needs_review: missing round-trip test), revised and accepted by run-662a5d1a8079d-163b2.

## Decision log

- **D1. No migration: the cause is already in the ledger.** The t28 sketch
  says no column holds the cause or `suspended_ms`. The `transitions` row the
  engine writes on a budget stop (`reason = limit_reached`,
  `to_state = budget_exhausted`) carries them in `detail_json`:
  `{"limit": "attempts" | "wall_clock" | "spend" | "admission" | "total",
  "suspended_ms": ..}` and, for a repair floor, `"cause":
  "repair_floor_exceeds_total"`. The live ledger (read 2026-12-15) holds 87
  such rows: 3 `attempts`, 77 `wall_clock`, 7 `total`. ADR-0036
  (`work.provenance`: an event is recorded once, by the code that witnesses
  it) argues against a second copy in a new column. The round-trip test
  pins the reader to the writer. A run whose row has no `suspended_ms`
  (written before v0.76.0) stays unknown, which is the ticket's "a live run
  with no stored cause stays unknown".
- **D2. The recipe's own budget rule.** The ticket names the `ByCause`
  mapping. A revision first trialled before `TYPED_GATE_BUDGET_CAUSE_FROM`
  had every budget stop settled errored by its gate; its rollback keeps them
  unknown, so the rollback never judges a recipe more strictly than the gate
  that admitted it. Every revision trialled since the cutoff, which is every
  revision a promotion could still bring, runs under `ByCause`.
- **D3. One rule, moved down.** `cycle.rs` is in `greenlift-routing`, which
  cannot call the `relais` crate (ADR-0075, dependencies point down). The
  cause type and its rule move beside `BudgetRule`, and the trial calls
  them, rather than a copy of the match in `cycle.rs`.
- **D4. The Sonnet baseline keeps budget stops unknown.** `due_rollbacks`
  passes `BudgetRule::Grandfathered` when it observes an implementation-tier
  run, so the baseline's runs read exactly as today. The ticket counts the
  recipe's own live runs; the comparison arm is not the recipe. A test
  through `due_rollbacks`: four accepted drawn Sonnet runs plus one drawn
  `attempts` stop leave the median on history, as before.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix,codex body-sha=d6b9de47477d -->
