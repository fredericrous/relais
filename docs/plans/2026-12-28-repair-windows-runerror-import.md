---
status: done
branch: prog/follow-ups/pearly-fjord-repair-red-main-since-aab9cb9c1-lint-test-window
repos: [relais]
adrs: []
ticket: relais:follow-ups/pearly-fjord-repair-red-main-since-aab9cb9c1-lint-test-window
plan-id: p-01MAXF0GHGRPMZ2YSZ9GMQPW7V
---
# Repair Windows RunError import

## Review panel
👉 **Decide:** none — approve if compiling the import on every platform is the whole Windows fix.
**Changed by review:** main's merge-commit run is the Windows check; the whole lib suite runs; the PR-miss reason is `rnd` mode.
📍 relais · 1 phase · next: Phase 1: drop the cfg(unix) on the RunError import. Panel: backend, lang:rust, tui, unix; codex.
**Verdicts:** 4 approve; 0 carried; words 308 → 352 (×1.14).
📄 Full reviews: [reviews](2026-12-28-repair-windows-runerror-import.reviews.md)

## Picture

```
 load.rs tests:  #[cfg(unix)] use RunError;   -- before: Windows lacks it
                 use RunError;                -- after: every platform
        |
 probed(), two origin tests (platform-neutral) compile on Windows
```

The import loses its unix gate, so the tests #1542 added for every platform
find `RunError` on Windows too.

## Goal

Main CI has been red since aab9cb9c1 (PR #1542): `lint` at its step "clippy
on the Windows target" and `test (windows-latest)` both fail to compile the
`greenlift-programme` lib tests with `cannot find type RunError in this
scope`. The test module of `crates/greenlift-programme/src/programme/load.rs`
imports `greenlift_core::procs::RunError` under `#[cfg(unix)]`, which was
right while only unix-only tests used it; #1542 added `probed` and two origin
tests that use it on every platform. Turn both jobs green.

## Non-goals

- No test is skipped or gated to unix: the three uses are platform-neutral
  (a probe closure returning `RunError::Spawn(NotFound)`), so they run on
  Windows too.
- No change to CI: why the PR did not catch it (the repo is in `rnd` mode, so a
  PR runs only the `mode` job and defers lint and tests to main, and the
  macOS push gate does not run `make lint-windows`) is named in the PR body, not changed here.

## Code review

- relais: lang:rust (backend, unix, tui left out: a test-only cfg line, no runtime, CLI or output change)

## Phases

- [x] Phase 1: in `crates/greenlift-programme/src/programme/load.rs`, drop the `#[cfg(unix)]` on the test module's `use greenlift_core::procs::RunError;` so every platform imports it.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Windows lint reproduces, then passes | `make lint-windows` before and after | before: E0412/E0433 on `RunError`; after: exit 0 | before: exit 2, one E0425 (rustc 1.94 reports the missing type as E0425, not E0412) and two E0433 on `RunError`, `could not compile greenlift-programme (lib test)`; after: exit 0 |
| The tests that use it | `cargo test -p greenlift-programme --lib` | exit 0, no failed test (host only; Windows is the main-run row) | exit 0: 880 passed, 0 failed, 1 ignored (macOS) |

The main-run check (`lint` and `test (windows-latest)` conclude `success` on
the merge commit's run, since the PR's CI runs neither job in `rnd` mode)
happens after the merge: it is carried in the PR body, with its fix-forward
rule, and not recorded here.

## Implementation review

- implementation-review: approve-with-changes; fixed: actual results recorded, Phase 1 ticked and plan done, the post-merge row moved to the PR body, E0425 observed (77k, 31 s).
- lang:rust: approve, no findings (41k, 18 s).

## Outcome

The import is unconditional; the Windows-target clippy build that failed on
main now passes locally.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=3a82348faaa3 -->
