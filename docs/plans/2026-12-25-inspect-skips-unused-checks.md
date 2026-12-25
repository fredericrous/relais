---
status: done
branch: prog/follow-ups/stormy-stork-an-inspect-run-waited-7244-s-for-a-host-slot-to
repos: [relais]
adrs: [ADR-0013]
ticket: relais:follow-ups/stormy-stork-an-inspect-run-waited-7244-s-for-a-host-slot-to
plan-id: p-01MANFEFQT2D6PDP88H0229NXN
---
# An unchanged inspect run skips checks nobody reads

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 3 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: not run, usage limit until 2026-12-26.
**Changed by review:** the skip keeps the sign-off gap and asks amont nothing; the report is named in the ending's `detail`, which the plugin shows.
**Verdicts:** 4 approve; 2 carried into implementation; words 758 → 880 (×1.16); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-25-inspect-skips-unused-checks.reviews.md)

## Picture

```
 today
   report --> verify copy --> setup --> 8 checks --> judge the report
                              (each one waits for a host slot)
                                   `--> budget_exhausted, report unnamed

 after this plan
   report --> same tree, no criterion reads a check --> judge the report
          `-> a criterion reads a check --> checks --> judge
                                   `--> budget_exhausted, report named
```

An inspect run's report used to wait behind every profile check; after this
plan it is judged at once unless a criterion reads a check's result.

## Goal

Run run-662f187d14ff2-40d1 (`kind: inspect`, no file changed, bare criteria)
had its report at 01:05, then verified a copy of the base for two hours: the
setup and each of 8 profile commands queued for a host slot, until the total
budget ended the run in `pre-commit-cargo-test`. Its bare criteria are settled
by the report (`settle_acceptance`), and a red check on the base's own tree is
the base's failure (SPEC §10): those checks could not have changed the answer.
The report sat in `attempt-1-result.txt`, but the outcome said only "the patch
and evidence are preserved".

## Behaviour

1. **Skip.** When a run is an inspection, its candidate's tree is the base's,
   the baseline has no outcomes to reuse, and no effective criterion (optional
   ones and attached holdouts included) declares evidence from a run or an
   attestation (`check`, named `test`, `amont_gate`, `holdout`), relais does not
   call `verify_candidate`: it runs neither the setup nor the
   profile's commands, makes no verification worktree and takes no host slot.
   Bare, `llm_review`, unnamed `test` and `human_sign_off` criteria allow the
   skip. The report review of `review: required` still runs, in the task tree.
   The acceptance gaps are still computed, so an unrecorded sign-off stops the
   run as today. amont is asked nothing, and no gap is derived from not asking.
   One verdict changes: a check that is red on the unchanged tree of a base
   amont proved green fails such a run today; it no longer runs.
2. **Said, never silent.** A `checks_not_needed` decision event gives the reason, and
   the receipt carries no check and a note: the profile's checks did not run,
   because the tree is the base's and no criterion reads one.
3. **Unchanged.** A baseline cache hit still puts the base's outcomes on the
   receipt. A criterion that reads a check, a changed tree, a `change` and a
   `verify` run everything as today.
4. **The report is named.** When an inspect run ends `budget_exhausted` and a
   worker reported, the ending's `detail` also says `; the worker's report is
   kept at <path>`: the newest non-empty `attempt-<n>-result.txt`, which the
   engine remembers when it writes it. It is added where the decision is
   recorded, so stderr, the `done` line the plugin turns into the outcome
   message, the ledger and `relais explain` all carry it. With no report, or on
   a `change`, the ending is as today.

## Non-goals

- The host slot queue, its fairness and its budget accounting.
- Fewer checks for a `change` or a `verify`, and for an inspection that names
  a check.
- Other endings' wording.

## Code review

- relais: backend, lang:rust (unix, tui left out: one ending sentence grows, no flag, no screen)

## Phases

- [x] Phase 1 — the skip: `crates/greenlift-verify/src/verify/settle.rs` (which
  evidence reads a run, an exhaustive match), `crates/relais/src/runner/verification.rs`
  (the verification with nothing to run), `crates/relais/src/runner/attempt.rs`,
  `crates/relais/src/runner/tests/mod.rs`
- [x] Phase 2 — the report named: `crates/relais/src/runner/attempt.rs`,
  `crates/relais/src/runner/engine.rs`, `crates/relais/src/runner/tests/budgets.rs`,
  `crates/relais/tests/it/release_scenarios.rs`
- [x] Phase 3 — docs: `docs/SPEC.md` §10, `changes/inspect-skips-unused-checks.md`,
  the ticket's Resolution

Existing inspect tests that pin how a check is judged on the base's tree (red
base, timeout, cache, timings, new failure) get a criterion that reads the
check, an optional one where the run must still be accepted: each keeps what it
observes.

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| runner test: inspect, bare criterion, setup and check that each write a marker file | accepted; no marker from the verification, no `verify-1` tree, no check on the receipt, the note and the event | as expected |
| runner test: inspect, `human_sign_off` criterion | no check runs; `needs_decision` naming the sign-off only | as expected; amont is not named in the pending receipt |
| runner test: skip with a profile naming `amont_checks` | accepted; no amont entry in the gaps, judged or not | as expected |
| runner test: baseline cache hit, bare criterion | the base's outcomes are on the receipt; no `checks_not_needed` | as expected |
| runner test: a `check` criterion, also as optional | the checks run | one run of the check in both cases |
| unit: each evidence kind, reads a run or not | `check`, named `test`, `amont_gate`, `holdout` do; the others do not | as expected |
| runner test: inspect with a `check` criterion cut by the total | `budget_exhausted`; the terminal's and the ledger's detail name the path; the file holds the report | as expected |
| binary test: the same with `--protocol` | exit 5; the `done` line's `detail` and stderr name the path | as expected, and `relais explain` too |
| binary test: `relais run --protocol`, inspect with a bare criterion and a check that writes a marker | exit 0; no marker, no `check_started`; `checks_not_needed` in the events, the note on the receipt, the report kept | as expected |
| existing test: a `change` that exhausts its budget | no report named | a new test instead, with a slow check: no report named |
| the first runner test on the old code | red | red with the skip off; with the skip and the naming off, 4 of the new tests fail and the other 522 pass |

## Features

- `features/run-a-task-verified.md`: the first Rule excepts an inspection that
  changed nothing and has no criterion that reads a run.

## Rollback

Revert the change; it writes no new state, and an older relais reads the receipt.

## Decision log

- relais implemented Phases 1 and 2 (run-6636be82c46c6-1a7a); its worker hit its
  wall time with the work done, and the successor verified the tree: every gate
  passed but `programme_clear`, a session start that timed out under load. That
  file passes alone (14 tests), and so do the test binaries after it.
- An inspection's last line now says "the evidence is preserved", without a
  patch (carried from the panel).
- A holdout never attaches to an inspection
  (`a_holdout_attaches_by_type_scope_and_mandatory_naming`), so only a declared
  one keeps the checks; reading the effective criteria is a safeguard.
- The budget tests passed at 8 s and 20 s totals in a full suite run under the
  host's load; the totals are now 16 s and 40 s.

## Implementation review

- implementation-review (opus): approve on the delta. Round 1's two findings fixed: the feature Rule, a binary test of the skip (183k tokens, 93 s).
- backend (sonnet): approve on the delta. Budget totals doubled; the attached-holdout case cannot occur (127k tokens, 144 s).
- lang:rust (sonnet): approve on the delta. `ran_commands` is false on the skip (117k tokens, 60 s).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=4f692a545ddc -->
