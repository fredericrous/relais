---
status: done
plan-id: p-01MB12HSTDVDBPBQX7CEN51C6A
branch: prog/fleet-orchestrator/jade-ermine-the-stranded-pass-keeps-its-error-causes
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/jade-ermine-the-stranded-pass-keeps-its-error-causes
---
# The stranded pass keeps its error causes

## Review panel
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Verdicts:** all approve-with-changes or approve; lows and mediums carried; words 573 → 943 (×1.65, findings on unverifiable claims).
👉 **Decide:** none — approve if causes on stderr, not in the ledger, are enough.
**Changed by review:** testable intake lines; causes asserted on stderr; `ci wait` exit 11 keeps its cause.

## Picture
```
 fetch, board, probe, forge ─▶ ReadError ─▶ read_again ─▶ next: <cmd>
 claim store error ─────────────────────────▶ stderr, once
 ci wait, pr view ─▶ Probed::causes ────────▶ stderr <repo> <branch>
 listing notes, load_listed error ──────────▶ stderr <slug>
```
Each cause reaches stderr; only a failed read also picks a `next:` command.

## Goal
A person or the tick reading `greenlift programme stranded`'s stderr sees why a
read failed, and gets the command that shows that failure. Today five places
drop the cause (lemon-cave review findings, PRs #1387 and #1399).

## Non-goals
No change to what the pass does: classes, steps, exit codes, ledger, events and
the `--format json` rows stay as they are. No other `.ok()` in the drive.

## Code review
- relais: backend, lang:rust, unix (tui left out: stderr lines only, no screen)

## Behaviour
All under `crates/`. The new cause lines are diagnostics: they go to stderr
with `eprintln!`, not `Context::say`, so `--quiet` keeps them.

1. **Claim store.** `live_claim` in
   `greenlift/src/cli/programme/stranded/repository.rs` still answers `None`, and
   now says the store's error on stderr, once per distinct message per
   repository pass.
2. **Typed read failure.** A new `ReadError` in `repository.rs` with variants
   `Fetch(CommandError)`, `Board(CommandError)`, `BoardShape(BoardError)`,
   `Probe(ProbeError)` and `Forge(&ForgeError)`, implementing `Display` (same
   words as today) and `source()`. `CommandError` keeps the program, the first
   argument and either the spawn or timeout text, or the exit code and last
   line. `read_again` matches the variant; no `starts_with` on a message.
   `Fetch` gives `git -C <dir> fetch origin` also when `git` did not run or
   timed out (today `git: …` falls to the dry run).
3. **Forge operation.** `ForgeError`'s `operation` becomes an `enum Operation`
   with the same `Display` words and `fn is_gh()`, so `read_again` picks the
   `gh pr list` hint without reading text. `git config`, `git remote` and
   Forgejo operations keep today's hint (the dry run).
4. **Dropped causes.** `Forge::checks` returns
   `Result<CheckRead, ForgeError>`, where `CheckRead` carries `checks: Checks`
   and an optional diagnostic. Exit 11 keeps `Checks::Pending` and carries
   its code and last line as a diagnostic; exit 75 keeps `Checks::Pending`
   without a diagnostic. Both preserve existing classification and pass
   exit behavior. `gh_red` returns `Result<Checks, ForgeError>`;
   `Forge::merged` returns
   `Result<bool, ForgeError>` (a new variant for a `merge-after:` name that is
   no repository; an unexpected `greengate ci wait` exit is `Run` with its
   code and last line). `probe` collects them in
   `Probed::causes: Vec<(String /* branch */, ForgeError)>`, including the
   optional `CheckRead` diagnostic. Failed reads leave their facts `None`
   as before; exit 11 retains `Some(Checks::Pending)`. Its diagnostic gets
   the ci-wait `next:` command even without a branch failure line. A `merged` error from `may_contain` is filed under the
   branch being judged and names the candidate's pull request number; the
   candidate still counts as waiting. `repository.rs` prints each as
   `greenlift: stranded: <repo> <branch>: <cause>`, once per distinct line,
   directly above that branch's failure line when it has one, after the
   `should_stop()` return: a command a signal or the stop file cut short is no
   cause. These lines use `eprintln!`, so `--quiet` keeps them. For a
   `greengate ci wait` cause, that failure's `next:` is
   `(cd <dir> && greengate ci wait --pr <n> --wait 0)`.
5. **`driven_slugs`**
   (`greenlift/src/cli/programme/drive/intake.rs`): the listing's notes are
   printed whenever there are any, not only when a map may be missing, and a
   `load_listed` error is printed as `greenlift: <self.slug>: map <slug> cannot
   be read, its branches wait: <error>`; both only when the gate was
   not cut and nothing interrupted, as today. A function returns these lines
   (so a test can assert on them); they are printed after the final
   `note_cut_at`, so a cut read is never reported as a map's error.

## Phases
- [x] Phase 1 — the five causes and their tests:
  `crates/greenlift-programme/src/programme/stranded/forge.rs`,
  `crates/greenlift-programme/src/programme/stranded/probe.rs`,
  `crates/greenlift-programme/src/programme/stranded/probe/tests.rs`,
  `crates/greenlift/src/cli/programme/stranded/repository.rs`,
  `crates/greenlift/src/cli/programme/drive/intake.rs`,
  `crates/greenlift/src/cli/programme/drive/intake/tests.rs`,
  `crates/greenlift/tests/programme_stranded.rs`, and
  `changes/stranded-pass-error-causes.md` (`amont changelog new`).

## Decision log
- 2026-12-29 — causes go to stderr, not into `Class` or the ledger, because the
  ticket accepts either and `Class` is stored and compared.
- 2026-12-29 — the ci-wait command is a failure's `next:` only when that failure
  is a failed checks read; otherwise it sits under its cause, so an unrelated
  failure keeps its own command.

## Verification
- Phase 1: a probe test with `greengate ci wait` exiting 2 and one with the
  forge's pull view failing → the branch's `Unknown` class as before and
  `Probed::causes` holds the command's last line. A third covers a failed
  `merge-after:` read of a candidate holder. The test `Stub` gains stderr and
  a failing `pr view`.
- Phase 1: integration cases for ci-wait exits 11 and 75 under
  `--quiet --format json`: both retain the previous pending class, outcome
  and pass exit code; 11 prints its last-line diagnostic and ci-wait retry
  command exactly once, while 75 prints neither.
- Phase 1: an integration test in `programme_stranded.rs` with an unreadable
  claim store and two ticket branches → stderr names the store's error exactly once. A second with `greengate ci
  wait` exiting 2, under `--quiet --format json` → the cause line is on stderr
  once and stdout parses as JSON; the line directly after it is that branch's failure, whose `next:` is `(cd <dir> && greengate ci wait --pr <n> --wait 0)`.
- Phase 1: unit tests of the `next:` choice: `Fetch` whose `git` did not run
  or timed out → `git -C <dir> fetch origin`; a `gh` `Operation` → the
  `gh pr list` hint; `git config` and Forgejo operations → the dry run.
- Phase 1: intake tests on the returned lines: a map that `load_listed`
  cannot load → a line with the slug and error; an unreadable map with no
  extra note → its note; a cut gate → no line.
- Phase 1: `greenlift programme stranded --dry-run --repo relais` built from the
  branch, on this host, with `--format json` → same exit code and rows as the
  binary built from `main`, run back to back.

## Verification results
Observed on 2026-12-29 on the rebased tree.
- Probe, `ReadError` hint and intake tests: `programme::stranded` library tests 121 passed; stranded and intake binary tests 41 passed.
- `programme_stranded`: 10 passed, the claim-store, `ci wait` 2 and `ci wait` 11/75 cases among them.
- Fixtures for equivalence: exits 11 and 75 keep class `waiting`, reason `checks pending`, outcome `nothing`, exit 0. No write-mode fixture was added.
- Live dry run, `--json --repo relais`, `main`'s binary then the branch's: both exit 0, 1578 rows, no difference.
- After the last review fix, `cargo test -p greenlift --test programme_drive --test programme_stranded`: 96 passed and 10 passed, 0 failed. The full suite is CI's.

## Implementation review
- Before the handoff: every seat ended approve or approve-with-changes, findings fixed.
- implementation-review on the rebased tree: approve-with-changes (3), then Delta approve-with-changes (1 low, plan text, corrected); 173k/103s, 69k/28s.
- backend: approve-with-changes (test gap, fixed), then approve; 91k/64s, 51k/20s.
- lang:rust: approve-with-changes, then approve; `deliberate:` CheckRead struct is the plan's; 81k/55s, 50k/15s.
- unix: approve; 71k/86s.

## Outcome
The five causes reach stderr. The run that built it ended `budget_exhausted`; its candidate was completed by hand.
No test drives the `merge-after:` `next:` through the binary. The feature `work-programme-tickets` gained no rule for the new lines (review drift).

## Full reviews (reference)
Sidecar: each reviewer's findings are in the session transcript and the plan-review ledger.
- Round 1 (sonnet): backend, lang:rust, tui, unix approve-with-changes; all 12 findings accepted.
- Round 2: the same four approve-with-changes; one high (untested claims) applied, 8 carried.
- Delta backend: approve. Codex: approve-with-changes; #1 (ci wait exit 11 cause) applied, #2 (fixture-only equivalence) carried. Backend after Codex: approve-with-changes, 2 lows carried.

Carried into implementation: a `merged` cause carries the looked-up PR (`merge-after <name>#<n>`, candidate #) in a type field, with its own `gh pr view <n> --repo <owner>/<name> --json state` next on GitHub; causes print also on the `forge_error` and `pass::run` error returns; the ci-wait `next:` command is printed once; fixtures, not only the live dry run, carry equivalence; the Picture caption also names the ci-wait `next:`.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=1ee6bb7f03d7 -->
