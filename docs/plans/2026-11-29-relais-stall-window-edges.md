---
status: active
branch: fix/hsa-t36
repos: [relais, greengate]
adrs: [ADR-0015]
plan-id: p-01M8JC3QX6SD7N2AYEB5QETSE5
---
# Relais stall window edges

## Review panel

none — approve if naming relais's own setting (not `greengate slots`) is the right next step.
📍 relais, amont · Phase 1 done · next: Phase 2 (amont close-out). Panel: backend, lang:rust, tui, unix (all opus); codex: not run (programme ticket agent).
**Changed by review:** check 2 runs with the variable set in the shell; the hint states the variable's precedence and "above {window_s} s"; `unix` code review kept.
**Verdicts:** round 2: 3 approve, 1 approve-with-changes (tui, two lows rejected); 3 carried into implementation; words 646 → 747 (×1.16); remove 0, merge 0.
📄 Full reviews: [2026-11-29-relais-stall-window-edges.reviews.md](2026-11-29-relais-stall-window-edges.reviews.md)

## Picture

none: one message gains a clause, one test loses its environment read, and one reader stops dropping a value; no shape to draw.

## Goal

Programme: amont `docs/programmes/host-slot-admission`, ticket
`t36-relais-stall-window-edges` (three gaps from relais#657, t33's review).
The programme's approval covers this plan (ADR-0080).

1. The stall reason (`SlotLineEnd::Stalled`'s `Display`, carried into the
   `blocked (admission_wait_exhausted)` detail) says what happened but not what
   to do. A run may now wait up to 30 min before it shows. It gains a next
   step in relais's own terms.
2. The engine test `a_runs_host_slot_stall_window_is_its_admission_budget`
   returns early, passing, when `GREENHARNESS_SLOT_STALL_S` is set in the
   environment. It gets a seam so it never reads the environment.
3. `heavy_with` reads the variable with `std::env::var(..).ok()`: a
   non-UTF-8 value becomes `None`, so the window silently falls back with no
   `stall_window_ignored` decision. It is reported like any other bad value.

## Non-goals

- No cross-tool name in the message (every Green Harness part is optional; a
  tool's message names its own settings): the hint names relais's
  `[resources] admission_wait_seconds`, not `greengate slots`.
- The message's existing prefix (`the host slot line made no progress for
  <n> s at position <p>`) is kept word for word: t34's count after the release
  may match on it. "position" stays 0-based (t32 recorded it; changing it is a
  separate decision).
- `Unreadable` and `Ceiling` ends keep their text.
- No crate change, no default change, no release here.

## Code review

- relais: backend, lang:rust, unix (tui left out: one clause added to an existing reason; no flag, screen, stream or exit code changes)
- amont: none — the t36 ticket file and its Decisions line

## Behaviour

- **Message.** `Stalled` reads `the host slot line made no progress for
  {window_s} s at position {position}; run the task again once the line
  moves, or raise `[resources] admission_wait_seconds` above {window_s} s to
  wait longer (`GREENHARNESS_SLOT_STALL_S`, when set, wins over the setting)`.
  The `Display` does not know which source set the window, so one fixed
  sentence states the precedence; both are relais's own inputs. "Above
  {window_s} s" because a setting under the 300 s floor changes nothing.
- **Engine seam.** `heavy_with(&budgets)` becomes a thin wrapper that reads
  the variable once and calls `heavy_with_stall(&budgets, setting)`; the
  engine test calls `heavy_with_stall(&budgets, None)` and no longer looks at
  the environment. No production caller changes.
- **Non-UTF-8.** `stall_window_for` takes `Option<&OsStr>`. A value that is
  not UTF-8 is a bad value: the default window and a complaint
  (`GREENHARNESS_SLOT_STALL_S={raw:?} is not a whole number of seconds from
  1; using <n> s …`, `raw` the `&OsStr`, whose `Debug` keeps today's quotes
  and prints `"\xFF"`; parsed through `to_str()`, `None` a bad value), said once per process as now. The reader is
  `std::env::var_os`.

## Phases

- [x] Phase 1 — the three items in relais, in
  `crates/relais/src/verify/heavy.rs` (the `Stalled` `Display` clause;
  `stall_window_for(setting: Option<&OsStr>, …)`),
  `crates/relais/src/runner/engine.rs` (`heavy_with` reads `var_os` and calls
  the new `heavy_with_stall(&budgets, setting)`; `stall_window` takes
  `Option<&OsStr>`), the tests in `crates/relais/src/verify/heavy/tests.rs`
  and `crates/relais/src/runner/tests/budgets.rs` (the engine test calls
  `heavy_with_stall(&budgets, None)` and drops its early return), and
  `CHANGELOG.md` (`## Unreleased`). t35 edits `SlotLineEnd` in `heavy.rs` at the same time: rebase on it before the PR. The conflict points are the `Display` match and the `stall_window_for` signature; any end row t35 adds keeps its own text.
- [ ] Phase 2 — amont close-out on branch `docs/hsa-t36`:
  `docs/programmes/host-slot-admission/t36-relais-stall-window-edges.md`
  (Resolution, `status = "closed"`) and its line in
  `docs/programmes/host-slot-admission/map.md`.

## Verification

| # | Check | Input | Expected |
|---|---|---|---|
| 1 | `a_stalled_line_ends_the_wait_and_the_row_says_so` (extended) | a 1 s stall | events carry the old prefix and `raise \`[resources] admission_wait_seconds\`` |
| 2 | `a_runs_host_slot_stall_window_is_its_admission_budget` | `GREENHARNESS_SLOT_STALL_S=5 cargo test -p relais --lib a_runs_host_slot_stall_window_is_its_admission_budget -- --nocapture` | `1 passed`; output has no `skipped:` line (on origin/main it prints `skipped: GREENHARNESS_SLOT_STALL_S is set in this environment`); asserts 1800 s and 300 s; `heavy_with_stall(&budgets, Some(OsStr::new("5")))` gives 5 s |
| 3 | `the_stall_window_defaults_to_the_admission_budget_with_a_300_s_floor` (extended, unix) | `OsStr::from_bytes(b"\xff")` | window = default, complaint names the variable, `\xFF` and `using 1800 s`; `"x"` keeps its quoted text |
| 4 | `cargo test -p relais --lib` through `greengate run --stamp cargo-test` | the tree | exit 0, `0 failed`, a stamp recorded for HEAD; checks 1-3 named among the passed tests |

## Observed (2026-11-29)

| # | Actual |
|---|---|
| 1 | `a_stalled_line_ends_the_wait_and_the_row_says_so` passed in the focused run below; it asserts the old prefix and the whole new clause (`raise … above 1 s to wait longer (… wins over the setting)`). |
| 2 | `GREENHARNESS_SLOT_STALL_S=5 greengate slot run … cargo test -q -p relais --lib -- --nocapture a_runs_host_slot_stall_window_is_its_admission_budget`: `1 passed; 0 failed`, no `skipped:` line (with the `Some("5")` → 5 s case). The origin/main `skipped:` line was read from the code (`budgets.rs:1163-1165` before), not run. |
| 3 | Lives in a separate test, `a_stall_setting_that_is_not_utf8_is_said_not_dropped` (unix), not in the floor test; the floor test carries the `"x"` quoted-form case. Both passed in the focused run: `GREENHARNESS_SLOT_STALL_S=5 … cargo test -q -p relais --lib -- --nocapture a_runs_host_slot_stall_window_is_its_admission_budget stall_window a_stalled_line_ends_the_wait_and_the_row_says_so a_stall_setting_that_is_not_utf8`: `4 passed; 0 failed`, on the pinned 1.94.1 (`"\xFF"` as asserted). |
| 4 | The pre-commit gate of 7242ec76f ran `cargo-test` (whole `-p relais` suite) and clippy: `31 check(s) passed`, exit 0. The `-q` output names no test, so checks 1-3 stand on the focused runs above. |

## Rollback

Revert the PR: the message loses a clause, the test regains its skip, and a
non-UTF-8 value is dropped silently again.

## Decision log

- 2026-11-29: next step names relais's setting, not `greengate slots`
  (the ticket's example), by the optional-parts rule.
- 2026-11-29: t35 closed evidence-only with no relais code, so Phase 1's
  rebase-on-t35 note did not apply; main had not moved at review time.
- 2026-11-29: plan review lows carried and not done: "once the line moves"
  (relais cannot show the line) and no test pinning the whole composed
  `blocked` detail (tui); implementation review lows kept deliberate below.

## Implementation review

- implementation-review (opus): approve-with-changes; 3 plan-record findings (tick Phase 1, actual results, check 3's test name) fixed here; 45k, 28 s.
- backend (opus): approve; lows deliberate: the fixed hint over a `from_env` flag (the plan's choice), no test of the `var_os` wrapper (would need `set_var`); 50k, 26 s.
- lang:rust (opus): approve; low deliberate: full `std::ffi::OsStr` paths kept, a style nit not worth a code round; 46k, 29 s.
- unix (opus): approve, no findings; 44k, 19 s.



<!-- panel: repos=relais,amont reviewers=backend,lang:rust,tui,unix body-sha=9f2d17949cd8 -->
