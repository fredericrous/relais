---
status: done
branch: prog/relais-modularise/t22-split-verify-mod
repos: [relais]
adrs: [ADR-0089]
ticket: relais:relais-modularise/t22-split-verify-mod
plan-id: p-01M9EKKKWFC21SD9ZJQAWPM26M
---
# Split verify/mod.rs along its jobs

## Review panel

👉 **Decide:** none — approve if a cut by job, with each child hiding its own helpers, reads better than one file.
📍 relais · 2 phases · next: Phase 1. Panel: backend, architect, lang:rust, po, tui, unix (sonnet); ⚠ codex: usage limit.
**Changed by review:** setup folds into run, inputs and worktree stay in `mod.rs`; `check_command` moves to run; receipt keeps its own file.
**Verdicts:** round 1 6 approve-with-changes/approve; round 2 backend approve; 0 carried; words 701 → 1146 (×1.63, fixes to wrong statements and checks); remove 0, merge 0.
📄 Full reviews: [2026-12-10-split-verify-mod.reviews.md](2026-12-10-split-verify-mod.reviews.md)

## Picture

```
          greenlift_verify::verify::<Item>   (every path kept)
                         |
  verify/mod.rs  errors, CheckOutcome, VerificationReport, Verified,
       |         integration gaps, input classes, worktree,
       |         pub use child::*, trailing mod tests (shared fixtures)
  +----------+-----------+-----------+-----------+-----------+
  |          |           |           |           |           |
settle      run         amont      baseline    receipt     (heavy, junit,
gaps,       one check,  hook        toolchain   receipt,    stamps, follow,
verdicts,   retries,    inventory,  and the     review      end, holdout,
settlement  JUnit,      attest,     baseline    records     terminal tests:
            profile,    waivers     cache                   as today)
            setup
```

The picture shows `mod.rs` keeping the shared types, the jobs with nothing
to hide and every public path, and one child file per job that hides
helpers, each ending in its own tests.

## Goal

`crates/greenlift-verify/src/verify/mod.rs` holds 2518 non-blank production
lines (`production_lines` in `scripts/check-module-cycles.py`), against the
programme's ceiling of 700. Split it into one child module per job, so that
each job's private helpers are private to that job's file and no file is
over 700. Behaviour does not change; every public item keeps its path
`greenlift_verify::verify::<Item>` through a `pub use` in `mod.rs`.

## Non-goals

- No change to any public item, signature, serde shape or behaviour.
- No change to `heavy.rs`, `junit.rs`, `stamps.rs`, `follow.rs`, `end.rs`,
  `holdout_run.rs` or `terminal_tests.rs` beyond import paths.
- No change to callers outside the crate.
- `mod terminal_tests;` stays declared in `mod.rs`: its helper re-runs
  `--exact verify::terminal_tests::helper_runs_a_check`, and a moved path
  would match no test and pass with nothing run.
- The one `holds-until:` waiver in the file (the heartbeat's
  `worker_events: 0`) is about worker waits, not file size: the split does
  not answer it, so it moves with its code unchanged.

## Code review

- relais: backend, lang:rust, architect (unix, tui left out: no command-line output or flag changes)

## Behaviour

Same behaviour, same public API, same test count (90 `#[test]` in the file's
text, of which 4 sit in string fixtures: 86 tests, 4 under `#[cfg(unix)]`). The new layout, with the
non-blank production lines measured on the cut ranges:

| Module | Job | Lines |
|---|---|---|
| `verify/mod.rs` | errors, `CheckOutcome`, `VerificationReport`, `Verified`, integration gaps, input classification, the verification worktree, re-exports | 532 before re-exports (measured on a dry-run cut) |
| `verify/settle.rs` | acceptance gaps, report verdicts, criterion settlement, independence | 586 |
| `verify/run.rs` | one check's process and run, timeout rerun, retries, log tail, JUnit read, check label, profile and setup runs | 636 |
| `verify/amont.rs` | amont hook inventory, attestation, waivers | 386 |
| `verify/baseline.rs` | toolchain resolution and the baseline cache | 299 |
| `verify/receipt.rs` | receipt and review records | 173 |

What each child hides from the rest of `verify`:

- `settle`: `NamedTest`, `find_named_test`, and the report
  verdict parsing (`Line`, `numbered`, `verdict_of`);
- `run`: `TimeoutRerun`, `run_with_retries`, `retryable`, `run_attempt`,
  `wait_following`, `log_tail`, `junit_file`, `read_junit`, and the check
  process builder `check_command` with `PERMISSION_MODE_ENV`; the profile
  and setup runs live here because they are the callers of that machinery;
- `amont`: `covers_gate`; it reaches the process builder through
  `repo_command`, `pub(super)` in `run`;
- `baseline`: its on-disk `Entry`, `StoredOutcome`, `Skipped`, `Kept`,
  `file_name_of`, the meaning version and the size budgets;
- `receipt`: which record fields a receipt leaves out when not recorded
  (`CandidatesRecord::is_not_recorded`, `LadderRecord::is_not_recorded`)
  and `change_kind`, the default kind of a receipt that records none.

Input classification (155) and the verification worktree (62) have no
private item: a file of their own would
only move lines (ADR-0089), so they stay in `mod.rs`. `mod.rs` re-exports each
child with one glob (`pub use settle::*;` and so on): no public item can be
left out, and `ambiguous_glob_reexports` under `-D warnings` refuses a name
two children export. Items a sibling's production code still needs become
`pub(super)`, never `pub`;
`LIST_FORMATS` keeps its `pub(crate)` reach through
`pub(crate) use amont::LIST_FORMATS`. A test that spans two jobs lives in
the child whose private items it touches; a test never widens an item's
visibility.

Tests move with the code they test: each child ends in its one trailing
`#[cfg(test)] mod tests`. `mod.rs` keeps its tests inline in its own
trailing `mod tests`, so `production_lines` does not count them; fixtures
more than one child uses (`command`, `named`, `declared`, `temp_dir`,
`reported`) are `pub(super)` there, and a child's tests reach them as
`crate::verify::tests::…`.

## Phases

- [x] Phase 1 — cut the file into child modules with their tests:
  `crates/greenlift-verify/src/verify/mod.rs`,
  `crates/greenlift-verify/src/verify/settle.rs`,
  `crates/greenlift-verify/src/verify/run.rs`,
  `crates/greenlift-verify/src/verify/amont.rs`,
  `crates/greenlift-verify/src/verify/baseline.rs`,
  `crates/greenlift-verify/src/verify/receipt.rs`
- [x] Phase 2 — close the ticket:
  `docs/programmes/relais-modularise/t22-split-verify-mod.md`

## Decision log

- 2026-12-10 — Cut by the ticket's job list (t01), with `Verified` and
  `integration_gaps` kept in `mod.rs`: `Verified` is what the jobs
  together produce, and `integration_gaps` (23 lines) is a report gap with
  no helper to hide.
- 2026-12-10 — Setup, input classes and worktree are not their own files
  (panel round 1): none has a private item to hide. The receipt is (round
  2): it hides its serde skip helpers, and without it `mod.rs` passes 700.
- 2026-12-10 — The measured counts go in the Resolution; a file over 700
  after the cut sends the plan back to the panel, never a by-hand move.
- 2026-12-10 — t20 (rebuild target lever) is open and does not touch
  `verify/mod.rs`: nothing to coordinate with it.
- 2026-12-10 — Done in this session, not as a relais run: a mechanical
  cut by line ranges plus compiler-driven visibility fixes, checked by the
  test count and `cargo check`.
- 2026-12-10 — Implementation deviations: `change_kind` lives in `receipt`
  (its only user), not `settle`; `LIST_FORMATS` keeps its `pub(crate)`
  reach through the `pub use amont::*` glob, not a separate line; the
  file's 90 `#[test]` are 86 tests (4 sit in string fixtures).
- 2026-12-10 — `run_attempt` (219 lines) and `acceptance_gaps` (117) move
  whole, and the commit gate's `greenspotter-size` flags them in their new
  files: each carries a dated `holds-until:` naming its length and the
  change that ends it, as t17's cut did; splitting them is not this ticket.
- 2026-12-10 — Implementation review: each child names what it takes from
  `verify` in a `use super::{…}` list instead of a glob, so the edges
  between jobs are written down; `settle` depends on `run` for
  `check_label` on purpose (a label is the command's identity, which `run`
  owns); the five new files join `features/run-a-task-verified.md`.

## Verification

- `cargo check --all-targets`, `cargo fmt --check` and
  `cargo clippy --all-targets -- -D warnings` pass → crate `greenlift-verify` with `--features greenlift-core/testing`: check, clippy `-D warnings` and fmt clean on the final tree
- `python3 scripts/check-module-cycles.py` passes → "54 modules, no cycles"
- No production file over 700: `production_lines` loaded from the script
  with `importlib`, non-blank lines counted for `mod.rs`, `settle.rs`, `run.rs`, `amont.rs`,
  `baseline.rs` and `receipt.rs` (the untouched siblings, `heavy.rs` among
  them, are not this ticket's) → `mod.rs` 536, `settle.rs` 573, `run.rs` 630, `amont.rs` 376, `baseline.rs` 282, `receipt.rs` 163
- The test count is unchanged: `cargo test -p greenlift-verify -- --list`
  on `origin/main` and on the branch gives the same total, and the 90 tests
  of `verify::tests` on `origin/main` are found in `verify::tests` plus the
  new children's `tests` modules (4 of them `cfg(unix)`, run on macOS) →
  the 90 were a text count: 86 tests (4 `#[test]` sit in string fixtures);
  `--lib -- --list` gives 236 on both trees, the same 236 leaf names, and
  86 = 11 `mod.rs` + 21 `settle` + 28 `run` + 7 `amont` + 10 `baseline` +
  9 `receipt`
- `cargo test -p greenlift-verify` passes, and `cargo check` of the
  workspace passes (callers through `verify::<Item>`) → `cargo test -p greenlift-verify --lib`: 234 passed, 2 ignored, 0 failed; `cargo check --workspace --all-targets` exit 0, no warning (every caller through `verify::<Item>` compiles); the workspace test suite is the push gate's `pre-push-cargo-test`, run by `amont land` before the push
- No public path lost: `cargo doc -p greenlift-verify --no-deps`, the file
  list of `target/doc/greenlift_verify/verify/` is identical on
  `origin/main` and on the branch → no page of `origin/main`'s list is missing (0 lines only before); the branch adds 73 redirect stubs under the private child modules (`settle/`, `run/`, …), which rustdoc writes for glob re-exports; no child's public name is shadowed by an item in `mod.rs`
- The hidden items stay private: no item in the "What each child hides"
  list carries `pub` or `pub(super)`, except `repo_command`, which is
  `pub(super)` by design → none
- The code moves unchanged: the sorted production lines of `origin/main`
  `verify/mod.rs` equal those across the new files, ignoring indentation,
  `use` and `mod` lines, module docs, visibility words and rewritten path
  prefixes (`super::`, `crate::verify::`), each rewritten line listed; this covers every string a
  person sees (the worktree `Drop` message, the gap texts) and the process
  code (`run_attempt`, `wait_following`, `log_tail`, the cache's
  write-then-rename) → differs only in the lines of multi-line `use` blocks; the added lines are module docs, imports, `mod`/`pub use` lines, `pub(super)` on `repo_command` and five test fixtures, and the two size waivers
- The `#[cfg(unix)]` count across `verify/*.rs` is the same → 4 before, 4 after

## Implementation review

- implementation-review (opus): approve-with-changes, then Delta approve-with-changes; plan record, waivers and `change_kind` fixed; moved `.ok()` discards deliberate: pre-existing, moved unchanged.
- backend (sonnet): approve-with-changes, then Delta approve; waivers now name length, limit and end condition.
- lang:rust (sonnet): approve-with-changes, then Delta approve; explicit `use super::{…}` per child, waiver names its gate.
- architect (sonnet): approve-with-changes, then Delta approve; edges named, feature map updated; `check_label` in `run` deliberate (see Decision log).
- Round 1 about 205k tokens, 73 s longest; Delta about 127k tokens, 93 s longest.

## Outcome

Shipped as planned with five child modules; the largest file is `run.rs`
at 630 non-blank production lines, `mod.rs` 536. Surprises: the size gate
flags moved functions in their new files (two dated waivers), the file's
`#[test]` text count overstated its tests by 4, and rustdoc adds redirect
stubs for glob re-exports of private modules.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,language,po,tui,unix body-sha=f87f4dda6ee4 -->
