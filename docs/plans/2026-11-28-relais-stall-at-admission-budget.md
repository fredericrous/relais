---
status: active
branch: fix/hsa-t33-stall-at-admission-budget
repos: [relais, greengate]
adrs: [ADR-0015]
plan-id: p-01M8J5FGBBBY4CAV8FB32NB2KZ
---
# Relais stalls at the admission budget

## Review panel

none — approve if the 1800 s default (not `None`, not 600 s) is the bet you want.
📍 relais, amont · 4 phases · 2 PRs · next: Phase 1. Panel: backend, lang:rust, tui, unix (all opus).
**Changed by review:** unbounded budget keeps `STALL`; runner wiring test added; window-size evidence and rollback written down.
**Verdicts:** round 2: 4 approve-with-changes, all applied; 3 carried into implementation (Phase 1 reads the env in `heavy_with` and passes it to `stall_window(setting, admission_wait)`, as test 3 says; Phase 2 header names both test files; the stall-reason next-step hint); words 1211 → 1570 (×1.30, fixes only); remove 0, merge 0.

## Picture

none: one default value changes inside an existing wait loop, so there is no shape to draw.

## Goal

Programme: amont `docs/programmes/host-slot-admission`, ticket
`t33-relais-stall-at-admission-budget` (parent t32, whose Resolution has the
evidence). The programme's approval covers this plan (ADR-0080).

relais's host-slot wait ends on a stalled line after the crate's 300 s
`greenharness_slots::STALL`. In the 7 days to 2026-11-28, 30 runs ended
`blocked (admission_wait_exhausted)` on that stall, 20 of them at the head of
the line, and in 8 of the 12 cases the journal still holds, someone was
admitted within 10 minutes: a full line behind long holders, not a wedged one.
After this change the default window is the run's `admission_wait_seconds`
(default 1800 s, floor 300 s), so a run behind a long holder keeps its place,
and a dead line still ends the run long before `total_seconds`.

## Non-goals

- No crate change: `WaitBounds.window` stays `Some(window)`. `None` (what t21
  gave `slot run`) would let a wedged line hold a run to its `total_seconds`,
  which is hours.
- The coordinator's model-work queue (`runner/launch.rs` `gate.admit` loop,
  amont t16) is untouched.
- The budget accounting (`Bound::Stall`, the overrun charged to the total
  only) is unchanged.
- No relais release here; it ships with the next one.
- relais installs no SIGINT/SIGTERM handler (`verify/heavy.rs:696`): a waiter killed in line frees its lock through the kernel but writes no end row. A wait up to 1800 s raises that exposure; it stays open, and the after-release ledger count reads unclosed wait rows as kills, not stalls.
- No next-step hint is added to the stall reason (for example `greengate slots`); to be filed as a follow-up ticket when this ticket closes (named in the final report).
- The journal's missing lease `id` on `deferred`/`stalled` rows and its ~36 h
  retention (t32's Not settled) stay open.

## Code review

- relais: backend, lang:rust (tui left out: only the number in an existing reason and one warning change; unix left out: no flag, stream or exit code changes)
- amont: none — the t33 ticket file, one map line, `docs/host-slots.md` and an ADR-0022 amendment paragraph

## Behaviour

- **Default window.** With `GREENHARNESS_SLOT_STALL_S` unset, a relais
  host-slot wait ends on a stall only after `max(admission_wait_seconds,
  300 s)` with no admission anywhere and no change of place. With the default
  machine setting that is 1800 s. A machine that set `admission_wait_seconds`
  below 300 gets 300 s, the old window. A wait with no run around it
  (`Budgets::unbounded()`, whose `admission_wait` is `u64::MAX / 4` s,
  `policy/budgets.rs:122`) gets `STALL` (300 s), not the `max`, so a dead line
  still ends it.
- **The override stays.** `GREENHARNESS_SLOT_STALL_S=<whole seconds ≥ 1>`
  replaces the window as given, with no floor: it is the test seam (the 1 s
  stall test) and the pilot's knob (`=600` in the 2026-11-27 plan). It is
  still read once at relais's edge (`runner/engine.rs`), never in the crate.
- **A bad override** (empty, zero, not a number) falls back to the default
  window above, not to 300 s, and the `stall_window_ignored` decision says
  `GREENHARNESS_SLOT_STALL_S="<text>" is not a whole number of seconds from 1;
  using <n> s (admission_wait_seconds, at least 300 s)` with the real `<n>` of the run that reads it first. Said once per process, as today; the source named in the text keeps it true for a later run whose `admission_wait_seconds` differs.
- **The end is unchanged in kind.** A stall still writes the `deferred` row
  with `"end":"stalled"` and ends the run `blocked
  (admission_wait_exhausted)`, candidate kept, with the reason `the host slot
  line made no progress for <window> s at position N`; `<window>` is now 1800
  by default.
- A moving line still outlives the budget (ADR-0015 items 2 and 7 unchanged).
- `HeavyAdmission::unmanaged()` (no slots, no run) keeps `STALL`: nothing
  queues there.

Answers to the ticket's questions: `GREENHARNESS_SLOT_STALL_S` stays as an
override (test seam and pilot knob). ADR-0015, amended 2026-11-28, says the
host-slot wait ends blocked once its line has made no progress for
`admission_wait_seconds` (at least 300 s), the env override aside.

## Phases

- [x] Phase 1 — the default window: a pure resolver
  `stall_window_for(setting: Option<&str>, admission_wait: Duration) ->
  (Duration, Option<String>)` in `crates/relais/src/verify/heavy.rs` (beside
  `HeavyAdmission`, re-exported through `verify` as needed), used by
  `stall_window()` in `crates/relais/src/runner/engine.rs`, which passes
  `budgets.limits().admission_wait` and keeps the env read and the `Once`.
  The resolver returns `STALL` when `admission_wait` equals
  `BudgetLimits::unbounded().admission_wait`, and `max(admission_wait, STALL)`
  otherwise.
  The field doc (`heavy.rs:640`) and the `WaitBounds` comment
  (`heavy.rs:1587`) say the new default.
- [x] Phase 2 — tests in `crates/relais/src/verify/heavy/tests.rs`:
  1. `stall_window_for`: unset with 1800 s → 1800 s; unset with 60 s → 300 s
     (the floor); `Some("1")` → 1 s with no complaint; `Some("x")` and
     `Some("0")` → the budget default with a complaint naming it; unset with
     `BudgetLimits::unbounded().admission_wait` (a wait outside a started run,
     `engine.rs:96`) → `STALL`, so it still ends on a dead line.
  2. The ticket's test: `Stall::new(<stall_window_for(None, 1800 s)>)`
     driven with `observe_at` on a `Queue` at position 0 with
     `reason: Some(SlotsFull)`, the last admission frozen at the join: at
     301 s idle it has not stalled, at 1799 s not yet, at 1800 s it has.
     `observe_at` and not `admit`, because `wait_in_line_paced` reads
     `Instant` and the `admitted-at` stamp on the real clocks, with no seam,
     so a 300 s idle through `admit` would cost 300 s of real time. It pins the
     resolver's number only; the wiring is test 3.
  3. A runner test (`crates/relais/src/runner/tests/`): an engine with
     `admission_wait_seconds = 1800` and `GREENHARNESS_SLOT_STALL_S` unset
     gives `heavy_with(&budgets).stall_window == 1800 s`; with 60 it gives
     300 s. It fails if `stall_window()` goes back to `Stall::window_from`.
     The env text is read once in `heavy_with` and passed to
     `stall_window(setting, admission_wait)`; the test skips with a printed
     note when `GREENHARNESS_SLOT_STALL_S` is set in its environment (the
     rollback and the pilot set it) and never calls `set_var`/`remove_var`.
  4. The existing `a_stalled_line_ends_the_wait_and_the_row_says_so` (1 s
     window set on the field) and the promote test (5 s) pass unchanged.
- [x] Phase 3 — the record: amend relais ADR-0015
  (`.adr/records/0015-a-moving-host-slot-line-outlives-the-admission-budget.md`):
  the front-matter `choice` text ("ends blocked after 300 s"), Decision items
  1 and 3, and the "sooner than the 1800 s budget" sentence, each marked
  `(amended 2026-11-28)`, plus an `## Amendment 2026-11-28` section with the
  t32 evidence and the rollback; regenerate `.adr/records/HEADS.md`
  (`greentopo heads --write`). `docs/SPEC.md` §9 (the
  `admission_wait_seconds` sentence, line ~386) gains one sentence on the
  host-slot wait; §24 (Task replay) states no window and is unchanged.
  `CHANGELOG.md` `## Unreleased` gets the entry.
- [ ] Phase 4 — amont docs PR (separate branch `docs/hsa-t33`, merged after
  the relais PR): `docs/host-slots.md` "When a wait ends" (the "Only relais
  keeps the stall rule … for 300 s" paragraph, the seam sentence and the
  table row `300 s` → `admission_wait_seconds`, at least 300 s, from relais's
  next release); an `## Amendment 2026-11-28: relais stalls at its admission
  budget` paragraph in `adr/0022-waits-end-on-a-stalled-line.md` (its two
  amendments say "relais keeps the crate's stall rule");
  `docs/programmes/host-slot-admission/t33-relais-stall-at-admission-budget.md`
  Resolution and `status = "closed"`; its Decisions line in
  `docs/programmes/host-slot-admission/map.md`.

## Decision log

- 2026-11-28 — window = `max(admission_wait, 300 s)`, not `None`, because
  relais's other bound is `total_seconds` (hours): a dead line must still end
  a run (t32).
- 2026-11-28 — window size 1800 s, not 600 s: the 12 journal cases' next admissions came after 53, 65, 88, 192, 308, 495, 531, 550, 901, 997, 2229 and 2642 s, so 1800 s would have kept 10 of 12 runs waiting and 600 s only 8; a dead line costs 1500 s more per run than at 300 s.
- 2026-11-28 — the env override keeps no floor, because the 1 s seam test and
  pilots need short windows; the floor is for the machine setting only.
- 2026-11-28 — `docs/host-slots.md` and ADR-0022 are amont's, so they ride
  the amont docs PR, not this one.

## Verification

- `greengate slot run --max-wait 3000 -- cargo test -p relais --lib
  verify::heavy::` → `stall_window_for` cases (unset/1800 → 1800 s;
  unset/60 → 300 s; "1" → 1 s; "x"/"0" → budget default plus complaint;
  unbounded → 300 s) and the 301/1799/1800 s `observe_at` case hold;
  `a_stalled_line_ends_the_wait_and_the_row_says_so` still ends at 1 s.
- `cargo test -p relais --lib runner::` → the budget and queue-recovery tests
  (`admission_wait_seconds = 1/2/60`) pass: their default window is now 300 s,
  as before. The runner wiring test (1800 → 1800 s, 60 → 300 s) passes, and
  fails when `engine.rs` `stall_window()` is put back to `Stall::window_from`
  (checked by reverting that line once).
- Pilot (relais binary from this branch, no install): with no
  `GREENHARNESS_SLOT_STALL_S`, a 1-slot `GREENHARNESS_SLOT_DIR` scratch queue
  held by `greengate slot run -- sleep 400` and a `relais verify` dry check
  queued behind it → it is still waiting at 330 s and runs after the holder
  releases, no `stalled` row in the scratch `waits.jsonl`; the run's events show
  a `WaitingForSlot` with `waited_s` of at least 330 and no
  `admission_queue_ended` decision. If a pilot run is
  not possible without the plugin (`relais run` refuses outside it), the
  focused tests stand as the check, and that is said here.
  Observed 2026-11-29: the pilot was not run (`relais run` refuses outside the
  plugin and the host was loaded); the focused tests stand as the check.
- `greentopo check` (or the repo's ADR lint) passes on the amended ADR, and
  `relais programme check docs/programmes/host-slot-admission` exits 0 in
  amont.

## Rollback

Set `GREENHARNESS_SLOT_STALL_S=300` on the machine, or revert the relais PR;
neither writes data.

## After release

- One workday of the ledger after the install: no run blocked `host slot line
  made no progress` at position 0 with another job admitted within the next
  10 minutes (t33's Answer looks like).

## Observed (2026-11-29)

- `cargo test -p relais --lib -- stall_window a_line_with_no_admission a_stalled_line a_runs_host_slot` → 4 passed (resolver cases; 301/900/1799 s not stalled and 1800 s stalled; the 1 s stall-row test unchanged; the engine wiring test).
- Full `cargo test -p relais --lib` → 2814 passed, 5 ignored; `install::` pinned tests → 87 passed; `cargo clippy -p relais --all-targets -- -D warnings` clean.
- Mutation: with `stall_window` put back to `Stall::window_from`, the wiring test failed (left 300 s, right 1800 s); restored.
- Runner tests with `admission_wait_seconds` of 1/2/60 passed in the full run.
- `relais programme check docs/programmes/host-slot-admission` (amont worktree) exited 0.

## Implementation review

- implementation-review: approve-with-changes; ticking phases and recording Verification fixed here; unbounded-message wording `deliberate: unreachable in a run, said once, and the ticket text names the 300 s floor`.
- backend: approve-with-changes; non-UTF-8 env value reads as unset `deliberate: unchanged from before this change (the old code also used .ok())`; unbounded-message source `deliberate: same as above`; test skip when the variable is set `deliberate: the plan asks for it; the PR body says so`.
- lang:rust: approve-with-changes; magic `unbounded()` comparison `deliberate: one source (BudgetLimits::unbounded), reviewed at plan round 2`; twin parse rule with `Stall::window_from` `deliberate: crate unchanged by plan`; skip-when-set as above.
- Phase 4 (amont docs PR) is the next phase; status stays `active` until it merges.

<!-- panel: repos=relais,amont reviewers=backend,lang:rust,tui,unix body-sha=64af890fc521 -->
