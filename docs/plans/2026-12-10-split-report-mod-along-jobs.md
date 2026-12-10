---
status: done
branch: prog/relais-modularise/t24-split-report-mod
repos: [relais]
adrs: [ADR-0089, ADR-0080]
ticket: relais:relais-modularise/t24-split-report-mod
plan-id: p-01M9ENVEHKJXX4BVPJFXHXRSYP
---
# Split report mod along its jobs

## Review panel
👉 **Decide:** none — approve if a split that keeps every public path and proves byte parity on all 8 dimensions is enough.
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-5); codex: not run (programme drive).
**Changed by review:** parity on a ledger snapshot with `--no-import`, all 8 dimensions, stderr and exit; `cohort_key` test moves; `pub(super)` surface.
**Verdicts:** round 1: 4 approve-with-changes; round 2: 3 approve, 1 approve-with-changes; 2 carried; words 767 → 901 (×1.17); remove 0, merge 0.
📄 Full reviews: [2026-12-10-split-report-mod-along-jobs.reviews.md](2026-12-10-split-report-mod-along-jobs.reviews.md)

## Picture

```
 today                           after this plan
 -----                           ---------------
 ledger --> mod.rs (1373)        ledger --> build.rs --> Cohorts
            runs_report 377                   |         (cohort.rs)
            render      265                   v             |
                |                         Report (mod.rs) <-'
                v                             |
              text                            v
                                          render.rs --> text
                                              |
                                              v
                                   CohortReport::render (cohort.rs)
```

A report used to be read, grouped and printed by two long functions in one
file; after this plan `build` reads the ledger, `cohort` groups the tasks,
`mod` holds the model and `render` prints it.

## Goal
`relais-modularise` t24: `crates/greenlift-report/src/report/mod.rs` holds 1373
non-blank production lines against the Destination's ceiling of 700, and two
functions over ADR-0089's 100-line mark (`runs_report` about 377 lines,
`Report::render` about 265), each under a `holds-until: 2027-03-01` waiver that
names this story. Split the file into child modules, each hiding something its
callers no longer need to know, and break both functions up, so every file is
at most 700 lines and the three waivers go.

## Non-goals
- No behaviour change: the same text, the same JSON, the same ledger reads'
  results. No public item renamed or removed: every item `pub` at
  `greenlift_report::report::` today stays reachable there (re-exports).
- The sibling files (`harness.rs` 843 lines with tests, `decision_data.rs`,
  ...) are not touched beyond a path fix the move forces.
- No new crate, no dependency change.

## Code review
- relais: backend, lang:rust (unix, tui, architect left out: no command line, output or edge changes; lines move inside one module)

## Behaviour
Unchanged. `relais report` prints byte-identical text and JSON for the same
ledger, with and without `--by`.

## Design: what each file hides
- `report/mod.rs`, the report model and the module's face: the module docs,
  the `mod` lines and `pub use` re-exports, `REPORT_SCHEMA_VERSION`, `Report`,
  `RunLine`, `TaskLine`, `SpendLine`, `TrialSpend`, `OrchestrationSummary`,
  `EnforcementReport`, `cost_line`, `completeness_label`. It no longer imports
  the ledger. The end-to-end tests (a ledger in, `runs_report` and `render`
  out, with their shared fixtures) stay in its `mod tests`: they test the
  module's public surface, not one child.
- `report/cohort.rs` (`--by` cohorts): `Dimension`, `Cohort`, `CohortReport`,
  `RECIPE_OBSERVATIONAL_NOTE`, the per-dimension key and run filter, the rate
  arithmetic, and two moves out of the big functions: a `Cohorts` accumulator
  (`new(dimension)`, `add_task(ledger, task_row, runs_of_task)`, `finish()`)
  that takes the per-task block of `runs_report`, and
  `CohortReport::render`, the cohort section of `render`. Hidden:
  `CohortTaskRow`, `ArmSeen`, the cohort `BTreeMap`, and the replay tally.
  The rate unit tests move here, and so does `a_task_unknown_in_a_dimension_lands_in_the_named_unknown_bucket` (it calls the private `cohort_key`), with its own `temp_dir` wrapper over `greenlift_core::test_support::temp_dir`; `report::tests::temp_dir` is not reachable from `cohort::tests`. If the file passes 700 lines, its replay
  part (`ReplayArm`, `ArmCount`, `ReplayTally`, `replay_arms`, `arm_counts`,
  `arms_seen`) becomes `report/cohort/replay.rs`.
- `report/build.rs`: `runs_report`, broken into a run-lines pass, the review
  stop tallies, the task-spine pass, and the totals, each under 100 lines;
  with `accepted_by_person`, `review_facts`, `spend_line` and
  `reviewer_failure_cause` (re-exported, it is `pub`). Hidden: every ledger
  read the report makes.
- `report/render.rs`: `impl Report { render, push_* }`, broken into run lines,
  run totals, task totals and open decisions, each under 100 lines;
  `TrialSpend::line`, `reviews_not_had_line`, `render_check_timings`,
  `human_ms`, `truncate_chars`. Hidden: the formatting helpers. Their unit
  tests move here (`the_check_timings_section_reads_per_label`, the two `reviews_not_had_line` tests, `truncate_chars_keeps_short_text_and_clips_by_character`), under `use super::*` in place of the `super::render_check_timings` paths.
- One behaviour-neutral change in the task spine: the per-task cohort flags
  (terminal, escalated, reviewed, duration) are read by `Cohorts::add_task`
  over the cohort's own run set instead of over every run of the task filtered
  by membership in that set; the set is a subsequence of the runs in the same
  order, so the reads and the sum order are the same.
- Intra-doc links that name a moved item get their new path.
- New internal surface is `pub(super)`: `Cohorts`, its `new`/`add_task`/`finish`, and `CohortReport::render`; nothing new becomes public API.

## Phases
- [x] Phase 1 — split and decompose: `crates/greenlift-report/src/report/mod.rs`, `crates/greenlift-report/src/report/cohort.rs`, `crates/greenlift-report/src/report/build.rs`, `crates/greenlift-report/src/report/render.rs`; remove the three `holds-until` waivers the split answers.
- [x] Phase 2 — the ticket's Resolution: `docs/programmes/relais-modularise/t24-split-report-mod.md`.

## Verification
- Test count: `cargo test -p greenlift-report -- --list | grep -c ': test$'` is 84 before and after.
- `cargo check --workspace --all-targets`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p greenlift-report`, `python3 scripts/check-module-cycles.py`: exit 0.
- `RUSTDOCFLAGS='-D warnings' cargo doc -p greenlift-report --no-deps`: exit 0 (moved intra-doc links).
- Size: every file under `report/` at most 700 lines by `production_lines`; every function in the new and kept files at most 100 non-blank lines, by greenspotter's `[size]` function signal (greenspotter.toml); `grep -n 'holds-until' crates/greenlift-report/src/report/{mod,cohort,build,render}.rs` prints nothing (mod.rs:1, :994, :1374 today).
- Byte parity: build `origin/main` and this branch; snapshot the real ledger once (`sqlite3 <state>/ledger.sqlite ".backup $T/ledger.sqlite"`, safe under WAL) and run each binary against that copy with `RELAIS_STATE_DIR=$T NO_COLOR=1`, `--no-import` (the default import writes the ledger, `cli/report.rs:76-79`) and a fixed `--since`: `relais report` and `--by` each of `task-class`, `tier`, `model`, `policy`, `repository`, `recipe`, `effort`, `task-type` (every `Dimension` value: the key, the run filter and `Cohorts::add_task` branch on it), and `--json` of each, 18 pairs. For each pair `diff` stdout, `diff` stderr and compare the exit status; plus one run against a state directory with no ledger. The snapshot's sha256 is unchanged afterwards. A difference both binaries show between two runs of their own (the live coordinator sentence, `decision_labels`' clock) is named, not counted.

## Verification record
Observed on the closing tree (ae2d221cc), input → expected → actual:
- test count → 84 and 84 → 84 before, 84 after; `cargo test -p greenlift-report` 84 passed.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `check-module-cycles.py` → exit 0 → exit 0 (the commit gate deferred its own clippy and test runs to CI on a busy host; both were run by hand through `greengate slot run`).
- `RUSTDOCFLAGS='-D warnings' cargo doc -p greenlift-report --no-deps` → exit 0 → exit 1, on six links to private constants in `decision_data.rs`, which this change does not touch (present on `origin/main`); none in the four files of the split.
- sizes → each file ≤ 700, each function ≤ 100 → `mod.rs` 173, `cohort.rs` 603, `build.rs` 365, `render.rs` 343; longest function `runs_report` 87 lines; `holds-until` grep over the four files prints nothing.
- byte parity → identical → 19 pairs (default and all 8 `--by`, text and `--json`, plus an empty state directory), on a `sqlite3 .backup` snapshot with its `registry/`, `--no-import`, `--since 2026-11-01`: 0 differing stdout, stderr or exit streams after normalising the open decisions' clock-driven ages (`waiting Ns`, `waited_seconds`, which drift between two runs of the same binary); snapshot sha256 unchanged. Run once on the first tree and again on the closing tree.
- carried from the panel's round 2: the empty state directory is the 19th pair (backend), the registry rides in the snapshot and the coordinator branch is left to the end-to-end tests (unix).

## Implementation review
- implementation-review (opus): approve-with-changes, Delta approve-with-changes; out parameters fixed; phases, parity record fixed; moved names and `.ok()` deliberate: moved verbatim; 250k tok, 260 s.
- code-review backend (sonnet): approve, round 1; reads unchanged, figures equal; one-snapshot reads a pre-existing follow-up; 73k tok, 35 s.
- code-review lang:rust (sonnet): approve-with-changes, Delta approve; doc, typed ids, imports, test paths fixed; `run_lines` name twice deliberate: different modules; 164k tok, 99 s.
- the pack refresh rides this branch as worktree-task's Start step sync, said in the PR.

## Decision log
- 2026-12-10 — end-to-end tests stay in `mod.rs`'s `mod tests`, because a separate `tests.rs` counts as production for `check-module-cycles.py` and they test the public surface of both `build` and `render`.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=5aa9714a64d4 -->
