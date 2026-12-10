+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/greenlift-report/src/report/mod.rs` along its jobs

## Question

`crates/greenlift-report/src/report/mod.rs` holds 1373 non-blank production lines (`production_lines` in
`scripts/check-module-cycles.py`, measured 2026-12-10), against the
Destination's ceiling of 700. t01 counted its jobs: cohort and replay statistics 567, rendering 411, the `runs_report` builder 372, the report model 243, spend and run line types 128 (t01's counts).
Its three waivers dated 2027-03-01 name this story: `runs_report` and `render` are to be broken up.
Split it into child modules, one per job or per group of jobs, so that no
file the split leaves is over 700 non-blank production lines. Each split
must hide something its callers no longer need to know (ADR-0089: a split
that only moves lines to clear the mark is not an answer). Behaviour does not
change. The split may change a crate's internal paths but not its public
items, unless a caller outside the crate already reaches them through a
re-export kept at the old path.

## Look at

- t01's section "Large files, non-test lines per job" (`t01-coupling-map.md`).
- `crates/greenlift-report/src/report/mod.rs` and its inline `#[cfg(test)] mod tests`; the tests move with the
  code they test.
- The `holds-until:` waivers in it (`grep -n holds-until crates/greenlift-report/src/report/mod.rs`): remove
  the ones the split answers.
- `code.size-signals` (decisions ADR-0089), through `greentopo resolve`.

## Answer looks like

- No production file the split creates or keeps is over 700 non-blank
  production lines. Any that is says why, with a `holds-until:` waiver.
- `cargo check --all-targets`, `cargo fmt --check` and
  `python3 scripts/check-module-cycles.py` pass, and the crate's test count
  is unchanged before and after the split.
- The Resolution lists the new modules with their line counts, and the
  waivers removed.

## Resolution

gist: `report/mod.rs` is split along its jobs into `cohort`, `build` and `render`, the report model staying in `mod.rs`; no file is over 700 production lines and `runs_report` and `render` are broken up, so the three waivers are gone.

Plan: [docs/plans/2026-12-10-split-report-mod-along-jobs.md](../../plans/2026-12-10-split-report-mod-along-jobs.md).

New and kept modules, non-blank production lines (`production_lines` of
`scripts/check-module-cycles.py`; 1373 in `mod.rs` before):

| file | lines | what it hides |
|---|---|---|
| `report/mod.rs` | 173 | the module's face: re-exports, `Report` and its line types, `cost_line` |
| `report/cohort.rs` | 603 | `CohortTaskRow`, `ArmSeen`, the replay tally, the rate arithmetic, the per-dimension key and run filter; callers see `Cohorts::{new, add_task, finish}` and `CohortReport::render` (`pub(super)`) |
| `report/build.rs` | 365 | every ledger read: `runs_report` in passes (run lines, review stops, task spine, totals), `accepted_by_person`, `review_facts`, `spend_line` |
| `report/render.rs` | 343 | the formatting helpers: `render` in sections that each return their text, `render_check_timings`, `human_ms`, `truncate_chars`, `reviews_not_had_line` |

Longest function now: `runs_report`, 87 non-blank lines (was about 377);
`render` 38 and its sections at most 50 (was about 265). The `cohort/replay.rs`
fallback was not needed.

Waivers removed (all three, `holds-until: 2027-03-01`): the file waiver on
`mod.rs:1`, the `runs_report` waiver (`mod.rs:994`) and the `render` waiver
(`mod.rs:1374`). Every public item stays at `greenlift_report::report::`
through re-exports.

Behaviour: byte parity of `relais report` between `origin/main` and this
branch, on one `sqlite3 .backup` snapshot of the real ledger (with its
`registry/`), `--no-import` and a fixed `--since`: 19 pairs (the default
report and every `--by` dimension, text and `--json`, plus an empty state
directory). After normalising only the open decisions' clock-driven ages
(`waiting Ns`, `waited_seconds`), stdout, stderr and exit status are
identical. The snapshot's sha256 was unchanged after the runs.

Tests: 84 before and after (`cargo test -p greenlift-report -- --list`).
The rate tests and the unknown-bucket test moved to `cohort.rs`, the
check-timings, reviews-not-had and `truncate_chars` tests to `render.rs`;
the end-to-end tests stay in `mod.rs`.
