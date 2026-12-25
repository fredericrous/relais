---
status: done
branch: prog/follow-ups/blue-thorn-ticket-id-tests-still-missing
repos: [relais]
adrs: []
ticket: relais:follow-ups/blue-thorn-ticket-id-tests-still-missing
plan-id: p-01MAJYQ6HV5QXMYYR6040WPW1T
---
# Ticket id tests still missing

## Review panel
👉 **Decide:** none — approved by the programme's approval (ticket session).
📍 relais · 1 phase · done. Panel: backend, lang:rust, platform, tui, unix (sonnet). ⚠ codex: usage limit until 2026-12-26, not run.
**Changed by review:** the hook test's environment is fixed; the mutants job installs greengate too; the skip is visible.
**Verdicts:** 3 approve, 2 approve-with-changes; 3 carried into implementation; words 623 → 796 (×1.28); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-24-ticket-id-tests-still-missing.reviews.md)

## Picture

```
new test                      real thing it crosses
----------------------------  -----------------------------------------
ref-only push, session tree   git push -> greengate pre-push -> origin
expired id                    old ref on origin -> refused -> redraw
unmerged branch's id          ref on origin, no file here -> redraw
lost server-side race         origin's ref lock held -> redraw
```

Each test runs the real `relais` binary against a local bare origin.

## Goal
The ticket-id allocator plan (`docs/plans/2026-12-18-ticket-id-allocator.md`)
listed three Phase 1 tests that were never written, and kept on purpose a
behaviour its review questioned. Write the three tests, and pin the kept
behaviour in a fourth that says why.

## Non-goals
- No change to the allocator, its exit codes or its messages.
- No change to greengate.

## Code review
- relais: backend, lang:rust, platform (unix, tui left out: tests and CI only, no command or output changes)

## Behaviour
1. **Ref-only push through the real hook.** In a repository where
   `greengate init` installed the hooks, with a trusted `greengate.conf`
   declaring a blocking pre-push check that always fails, `new-ticket` run from
   a linked worktree exits 0 and its ref is on origin. The control: a branch
   push from the same worktree is refused, and its output names that check.
   Without the control the test would pass with no hook installed.
   `init`, `trust`, `new-ticket` and the control push share one environment:
   `HOME`, `XDG_CONFIG_HOME` and `GIT_CONFIG_GLOBAL` under the scratch directory,
   so the developer's trust store is never written, and `GIT_HOOKS_BIN`, which
   the hook shim reads first, set to a wrapper that logs each call and runs the chosen
   greengate. The control push does not use
   the `git()` helper, which disables hooks.
2. **An expired reservation is not reused.** The pair the seed draws first is
   already held by a reservation dated 2020-01-01, which `ids` prints as
   `expired`. `new-ticket` with that seed exits 0 with `tries=2` and another
   pair, and the old ref still points at the same commit.
3. **An unmerged branch's id is not handed out again.** A ticket is committed
   and pushed on `feature` only. Back on the default branch, where its file does
   not exist, the same seed gives `tries=2` and another pair.
4. **A lost server-side race redraws.** Origin holds the lock file of the first
   drawn ref, as a concurrent push does. `new-ticket` exits 0 with `tries=2`. Git's
   words depend on its version: 2.56 says `reference already exists`, others
   `cannot lock ref` or `failed to update ref`. A unit test of `classify` pins those last
   two and says why they count as taken: the loser of two simultaneous creates sees
   them after the lease check passed, a redraw cures it, and when the cause is something
   else the cost is bounded by `MAX_TRIES`.

**When greengate is missing** (`code.test-skip-in-ci`, ADR-0117): test 1 skips on
a laptop and fails when `CI=true` or `REQUIRE_TEST_DEPS=true`. Both messages say
that greengate is missing, where it was looked for, and the fix; the failure also names
the variable that made it fatal. The skip line goes through `std::io::stderr()`, which
libtest does not capture, so plain `cargo test` shows it.
The helper is `test_deps.rs`, declared `#[cfg(unix)]` because its only caller is
unix-only and the Windows clippy step refuses dead code. It has only the missing-dependency kind: relais's
platform cases are `#[cfg(unix)]`, so the second helper would have no caller.

**In CI** `scripts/ci-install-greengate.sh` downloads greengate 6.24.0, pinned by
sha256, and passes its path as `RELAIS_TEST_GREENGATE`. The macOS and Ubuntu test legs
run it, and so does the mutants job, which runs the whole suite with `CI=true`. It stays off `PATH`, so the
rest of the suite keeps running with no sibling tool present
(`harness.standalone-tools`, ADR-0073). Locally the test takes greengate from `PATH`.
A set `RELAIS_TEST_GREENGATE` is final: when it names no executable, greengate is
missing and `PATH` is not searched.

## Phases
- [x] Phase 1 — the four tests and the helper:
  `crates/relais/tests/it/programme_ids.rs`,
  `crates/greenlift-programme/src/programme/ids.rs` (its unit tests only),
  `crates/relais/tests/it/common/test_deps.rs`,
  `crates/relais/tests/it/common/mod.rs`; the pinned download:
  `scripts/ci-install-greengate.sh`, `.github/workflows/ci.yaml`,
  `.github/workflows/mutants.yaml`.

## Verification
- Run the four tests → all pass; no `SKIPPED (missing dependency)` line.
- Mutation: drop `failed to update ref` and `cannot lock ref` from `TAKEN` in
  `ids.rs` → the two `classify` wording tests fail, test 4 passes; restored.
- Mutation: remove `--force-with-lease` and force the push in `ids.rs` → tests 2 and 3
  fail; restored.
- `RELAIS_TEST_GREENGATE=/nonexistent` with `REQUIRE_TEST_DEPS=true` → test 1 fails and
  names the variable; with neither variable set to true → it skips and says so.
- Test 1 with `GIT_HOOKS_BIN=/usr/bin/false` in the parent shell → passes.
- `make lint-windows` → exits 0.
- `scripts/ci-install-greengate.sh` as the Intel macOS runner sees it (`uname` answering
  `Darwin`, `x86_64`) → checksum OK, the binary runs. The macOS and Ubuntu logs are a
  pull request check, read there before the merge.

## Decision log
- 2026-12-24 — CI installs greengate rather than skipping, because ADR-0117 makes
  a missing tool a failure in CI (decided-by: agent, ADR-0080).
- 2026-12-24 — the two questioned wordings are pinned by a unit test in
  `crates/greenlift-programme/src/programme/ids.rs`, not by test 4, because the
  `TAKEN` mutation left test 4 green: git 2.56 answers a held ref lock with
  `reference already exists`. Test 4 stays as the end-to-end redraw.
- 2026-12-24 — the CI install step runs only when the suite does, against the round-2
  note that wanted it unconditional: three code reviewers found that a failed download
  would fail a leg a signature had already proven.
- 2026-12-25 — the installer gained the Intel macOS archive: CI's primary macOS leg is
  `macos-15-intel` (ADR-0123), and the first version knew Apple Silicon only.
- 2026-12-25 — stock option for the script: `gh release download` does the download; the
  rest is the checksum and one variable. greengate's own install puts it on `PATH`, which
  ADR-0073 rules out for this suite.

## Observed
- The 28 `programme_ids` tests → passed, no `SKIPPED` line.
- `TAKEN` without the two wordings → the new unit test and the older wording test
  failed; test 4 passed (see the Decision log). Restored → 12 of 12 passed.
- No lease and a forced push → tests 2 and 3 failed, the other two passed. Restored.
- `RELAIS_TEST_GREENGATE=/nonexistent` → skipped with its line; with
  `REQUIRE_TEST_DEPS=true` → failed, naming that variable.
- `GIT_HOOKS_BIN=/usr/bin/false`, and `GIT_DIR` set to another repository → test 1
  passed, and that repository gained no hook.
- clippy on both crates, all targets → exit 0.
- After merging main at v0.121.0 (2026-12-25): the 28 `programme_ids` tests and the 12
  `ids` unit tests → passed, no `SKIPPED` line; `make lint-windows` → exit 0.
- `mutants.yaml` run 51707569478 → success: greengate 6.24.0 installed, checksum OK. The
  check found no deleted test, so it did not run the suite.
- The installer as Intel macOS → checksum OK, `greengate 6.24.0` ran.
- Test 1 now logs the hook's calls. With `--no-verify` added to relais's push → it failed,
  `relais's push skipped the hook`. Restored → passed.

## Implementation review
- implementation-review (opus), after the merge of main: approve-with-changes; Intel macOS installer, plan record fixed (109k, 51 s).
- backend (sonnet): approve-with-changes; Intel installer and the hook-bypass assertion fixed (67k, 40 s).
- lang:rust (sonnet): approve-with-changes; variable list taken from `git_command` (58k, 33 s).
- platform (sonnet): approve-with-changes; Intel installer fixed (56k, 33 s).
- Delta (2026-12-25): all four approve; one plan wording fixed here (40k + 25k + 25k + 22k).

<!-- panel: repos=relais reviewers=backend,lang:rust,platform,tui,unix body-sha=e9313fafc534 -->
