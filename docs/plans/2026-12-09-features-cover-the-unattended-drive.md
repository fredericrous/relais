---
status: active
branch: prog/feature-map/t24-relais-feature-scenarios
repos: [relais, decisions]
adrs: [ADR-0093]
ticket: decisions:feature-map/t24-relais-feature-scenarios
plan-id: p-01M9DCQZMDR95MM95A4C3DWQMB
---
# Features cover the unattended drive

## Review panel

👉 **Decide:** none — approve if every new surface as a Scenario of `work-programme-tickets`, with the budget and pager as Rules, is the fix.
📍 relais, decisions · 2 phases · next: Phase 1. Panel: backend (sonnet-5-5); codex not run (markdown only, no risk).
**Changed by review:** the `check` Rule placed under its Scenario; Verification compares Rule numbers to the constants.
**Verdicts:** backend approve-with-changes, then approve (round 2); 0 carried; words 894 → 968 (×1.08); remove 0, merge 0.
📄 Full reviews: [2026-12-09-features-cover-the-unattended-drive.reviews.md](2026-12-09-features-cover-the-unattended-drive.reviews.md)

## Picture

```
 relais main today                       after this plan
 -----------------                       ---------------
 greencrag check     --> 54 moved paths   check        --> ok
 check --surfaces    --> 5 unmapped       --surfaces   --> ok
   programme drive, tick, notify           4 Scenarios + Rules in
   orchestrator (stop/start)               work-programme-tickets
   native session-state                    session-state: infra label
                                           (in the surface list, not relais)
```

The lint of relais's `features/` goes from 54 errors, and 5 surfaces with no
Scenario, to `ok`.

## Goal

The t10 pilot measure found real drift on relais `main`: four PRs added
behaviour with no Scenario or Rule in `features/`. #755 added `programme
drive` and `programme tick`, #758 the graded budget and `model_floor`, #759
the pager and daily digest, and #760 root-session watching. #773 has since
added the subscription windows to the budget. This plan adds the
missing Scenarios and Rules by rubric v8, so `greencrag check` passes on
relais, with and without the surface list.

## Non-goals

- No code change in relais: only `features/` and this plan.
- No change to greencrag, to rubric v8, or to the surface list in greencrag.
- No remapping beyond what the new surfaces and the moved paths need.

## Code review

- relais: none — docs-only change to `features/` Markdown; no code, no contract.
- decisions: none — the ticket's Resolution only.

## Behaviour

Where rubric v8 sends each surface:

- `cli:relais programme drive` and `cli:relais programme tick`: they are the
  automatic form of the steps a driver session takes by hand (claim, launch,
  watch, fold). By B6 they are Scenarios of `work-programme-tickets`.
  Their code, `crates/relais/src/cli/programme/` and
  `crates/relais/src/programme/`, is already that feature's (A2).
- Root-session watching (#760) has no surface of its own. It runs inside
  `watch --all --resume`, which only the tick calls. It gets no new Scenario
  (A6). Its outcomes become Rules, and the `tick` Scenario's Outcome names it.
- `cli:relais programme notify`: it shows the programme's events (held
  tickets, sessions given up, the kill switch) and a day's digest. By B3 a
  display joins the feature that owns what it shows, so `notify` is a
  Scenario of `work-programme-tickets`.
- `cli:relais orchestrator` (`stop`, `start`): it is the person's switch for
  the tick's starts. By B5, a switch that enables one feature is a Scenario
  of that feature. `surfaces_cli.py` yields a single key, because the
  subcommand enum lives in `cli/orchestrator.rs`, so this is one Scenario.
  `crates/relais/src/cli/orchestrator.rs` and
  `crates/relais/src/cli/orchestrator/` join the feature's `code`, since no
  feature owns them today.
- The graded budget, the windows and `model_floor`: by A4, a stop reason is
  a Rule of the feature that stops, so these become Rules. The refusal of a
  bad `model_floor` or `budget_downshift` becomes a Rule under the `cli:relais programme check` Scenario of `work-programme-tickets`.
- `cli:relais native session-state` (t26) appends a hook's state line. That
  is process plumbing (B1), so it goes to `infra:work-programme-tickets` in
  the surface list used for the check. That list is not in relais, so
  relais is unchanged by this.

The lint acceptance also needs the 54 `code-glob-empty` errors on `main`
gone. They come from the crate split: files under `crates/relais/src/`
moved into `crates/greenlift-*`. Each glob is rewritten to its rename
target from `git log --diff-filter=R`. `crates/relais/src/report` becomes
`crates/greenlift-report/src/report`. The owning feature does not change.

## Features

- `features/work-programme-tickets.md`:
  - Scenarios added: `cli:relais programme drive`, `cli:relais programme tick`, `cli:relais programme notify`, `cli:relais orchestrator`, each `after: -`.
  - Code added: `crates/relais/src/cli/orchestrator.rs`, `crates/relais/src/cli/orchestrator/`.
  - Rules added:
    - a drive pass starts nothing while the orchestrator is stopped, the map is not approved or standing, or its pause holds;
    - one model run per event, capped per pass and per day;
    - the tick drives even when its watch failed;
    - root sessions: a detached one that died mid-turn is resumed on a ladder, then given up once; an attached one is left alone; a stuck clear-relay gets one fresh session;
    - held tickets and given-up sessions page once per subject and UTC day, each kill-switch trip and each held wait once, plus one digest a day; the webhook address never appears in output;
    - stop leaves running sessions and their claims alone;
    - the graded budget: warn at 70%, cheaper ticket sessions at 85%, cheaper driver and event models at 95%; a stop at 100% on billed spend only;
    - notional spend follows the higher step of the 5-hour window and the week's pace;
    - `model_floor = "opus"` and `budget_downshift = "never"` hold a step back;
    - `check` refuses an unknown `model_floor` or `budget_downshift` value.
- The 8 feature files with moved paths (53 globs, plus the `report/` directory): `code` globs repointed to `crates/greenlift-*`, no other change.

## Phases

- [x] Phase 1 — edit `features/work-programme-tickets.md` and the 8 feature files with moved paths in `features/` in relais
- [ ] Phase 2 — after the relais PR merges, close the ticket in decisions: `docs/programmes/feature-map/t24-relais-feature-scenarios.md`

## Verification

- `greencrag check -C <worktree>` → `ok`, exit 0 (the base gives 54 `code-glob-empty`, exit 1).
- `greencrag check -C <worktree> --surfaces <list>` → `ok`, exit 0. The list is greencrag's P6 list (`docs/plans/2026-12-05-greencrag-build-plan.p6-surfaces.txt` at its `origin/main`), with its `cli:` keys regenerated on this base by `surfaces_cli.py`, P6 labels kept by key, and `cli:relais native session-state | infra:work-programme-tickets` added. The base gives 5 `surface-unmapped`: drive, tick, notify, orchestrator, session-state.
- `greencrag for crates/relais/src/cli/orchestrator.rs` → `work-programme-tickets`.
- Budget Rule: the 70/85/95/100% thresholds and the 5-hour and week windows in the Rule equal the constants in `crates/relais/src/programme/budget.rs`; the per-pass and per-day caps in the Rule equal those in `drive.rs`; page-once and digest Rules match `notify.rs`.
- A map with `model_floor = "bogus"` run through `relais programme check` → the problem from `programme/parse.rs`, which is the one the `check` Rule words.
- Each other new Rule is checked against `relais programme drive|tick|notify --help` and `relais orchestrator --help`.

### Observed (2026-12-09, relais base `d174a6065`, greencrag 0.1.0)

Input → expected → actual:

- `greencrag check -C <worktree>`: the base gives 54 `code-glob-empty`, exit 1; the branch → `ok`, exit 0 → `ok`, exit 0.
- `greencrag check -C <worktree> --surfaces <list>`: the base gives 5 `surface-unmapped` (drive, tick, notify, orchestrator, native session-state); the branch → `ok`, exit 0 → `ok`, exit 0.
- `greencrag for crates/relais/src/cli/orchestrator.rs crates/relais/src/cli/orchestrator/resumed.rs` → `work-programme-tickets` → `work-programme-tickets` for both.
- The budget Rules against `budget.rs`: `WARN_BP` 7000, `DOWNSHIFT_BP` 8500, `DOWNSHIFT_ALL_BP` 9500, `OVER_BP` 10000, `WINDOW_SECS` 5 h → 70/85/95/100%, 5 h → match. `holds_back` holds a step only for `model_floor = "opus"` or `never` → the Rule was too broad, and now names `opus` (review finding 1).
- The drive Rule against `drive.rs`: `RUNS_PER_PASS` 3, `RUNS_PER_DAY` 20 over a rolling 24 h, `MAX_ATTEMPTS` 3 starts in all, `haiku` and `opus` → 3, 20 in 24 hours, 3 starts, small and larger model → match.
- The page Rules against `notify.rs`: `ticket_held` and `session_given_up` are keyed by subject and day, `kill_switch_tripped` by trip time, `wait_held` by wait; `DIGEST_HOUR` 8 local → the first draft said once per kind, subject and day → fixed to match (review finding 2).
- The root Rules against `watch/roots.rs` and `watch/resume.rs`: the ladder is 0, 60 and 300 s, and only a session marked `working` is resumed → the draft said any dead session → fixed (review finding 3).
- A scratch git map with `model_floor = "bogus"` run through `relais programme check` → a problem on its line → `map.md:4: model_floor "bogus" is not one of opus|sonnet|haiku`, exit 2.
- `relais orchestrator stop --help` → running sessions and claims left alone, alerts still flow → that wording. `relais programme drive --help` → nothing starts while stopped, unapproved or paused, and a busy lock skips → that wording. `relais programme tick --help` → drive runs even if the watch failed → that wording.

## Implementation review

- implementation-review (opus): approve-with-changes, then approve-with-changes in the Delta; fixed the `model_floor`, page and resume Rules and the plan record; the Delta's low (stale plan wording) fixed here. 85k + 24k tokens, 90 s + 24 s.

## Decision log

- 2026-12-09 — The Features summary and one Verification line were reworded after the panel, to match the Rules the implementation review corrected. Only the plan's wording changed; the decisions did not.
- 2026-12-09 — Everything goes to `work-programme-tickets`, not to a new
  "drive unattended" feature: B6, B3 and B5 each answer before B9, and
  "when a case still seems open, merge".

<!-- panel: repos=relais,decisions reviewers=backend body-sha=4226232688d8 -->
