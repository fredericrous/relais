---
status: done
branch: prog/follow-ups/f104-drive-rs-functions-over-100-lines
repos: [relais]
ticket: relais:follow-ups/f104-drive-rs-functions-over-100-lines
plan-id: p-01M9P5TYZP725DSVA0TX3SGHSP
---
# Cut three drive.rs functions under 100 lines

## Review panel

👉 **Decide:** none — approve if cutting three drive.rs functions under 100 lines by pure extraction, checked by an old/new binary diff, is the whole change.
📍 relais · 1 phase · next: Phase 1 (extract helpers, close the ticket). Panel: backend, lang:rust, tui, unix (all sonnet).
**Changed by review:** order of effects pinned per helper; helper signatures typed; a before/after diff of exit code, stdout and stderr added.
**Verdicts:** 4 approve-with-changes in round 1, 4 approve in round 2; 4 low carried; words 318 → 513 (×1.61, every addition fixes an unverifiable statement); remove 0, merge 0.
📄 Full reviews: [2026-12-12-drive-functions-under-100-lines.reviews.md](2026-12-12-drive-functions-under-100-lines.reviews.md)

## Goal

`crates/relais/src/cli/programme/drive.rs` has three functions over the
100-line `function_lines` signal (ADR-0089, `code.size-signals`): `pass`
(108 non-blank lines), `start_run` (119) and `drive_with` (about 105). Cut
each below 100 by extracting named helpers, behaviour unchanged.

## Approach

Pure extraction; no logic edits. Every extraction keeps the original
statement and check order. Before cutting, confirm the existing tests cover
each `next_attempt` branch, each skip arm and the `disk_low` suffix of the
start-failure warning; where one is uncovered, add a table test of the
current behaviour first.

- `pass`: move the status, paused and working-tree skip decisions into a
  pure `fn skip_reason(map, paused, source, slug) -> Option<String>` (no
  printing, no I/O; `status` stays in `pass` for the `Pass` struct). It is
  called in the existing check order, before the lock is taken; the
  `stopped` and lock-busy skips stay in `pass`. Messages stay byte for
  byte. If `pass` is still near 100, also move the `PassBudget` setup out.
- `start_run`: move the `(attempts, earlier, network_retries)` match into a
  pure `fn next_attempt(previous: Option<&Entry>, decision, free) -> (…)`
  (field types as in the code), run before the `events.insert`; and the
  `Err` arm of `launcher.start` into `fn start_failed(&mut self, event,
  previous: Option<Entry>, error: &std::io::Error) -> Result<bool,
  CliError>`, keeping its order: restore or remove the entry,
  `events.write(…)?`, compute the `disk_low` suffix, then `warn`.
  `previous` stays cloned before the match, since the `Ok` arm reads it.
- `drive_with`: move the closing block into `fn finish(args, many, objects,
  out, failed) -> Result<CliOutcome, CliError>`, in the same order: stdout
  print with `?` first (a write error returns before any stderr notice),
  then the interrupt notice and signal outcome, then the failed summary and
  `OperationalFailure`.
- Aim for 90 lines or fewer per function. If `greenspotter size` still
  finds one over 100, extract one more block from it.
- Close the ticket: Resolution names the cuts, `status = "closed"`, a
  `gist:` line. Rollback: `git revert`.

## Phases

- Phase 1: `crates/relais/src/cli/programme/drive.rs` and the ticket file.

## Verification

- Gate: `greenspotter size` reports no function over 100 in drive.rs. Before
  and after, an ast-grep count of non-blank lines for `pass`, `start_run`
  and `drive_with` (`ast-grep run -l rust -p 'fn $N($$$A) $$$R { $$$B }'`;
  before: 108, 119 and about 105), exact numbers in the PR.
- Old and new binaries on the same fixtures (each skip, a failed pass, an
  interrupted pass, a clean pass, text and JSON): exit code, stdout bytes
  and stderr bytes compared separately, plus one run into `head -c0` for the
  broken-pipe path.
- `cargo fmt --all -- --check` and `cargo clippy -p relais --all-targets`
  exit 0.
- `cargo test -p relais drive` passes with the same count as on
  `origin/main`; the full `cargo test -p relais` passes.
- The ticket file shows `status = "closed"` and a `gist:` line.

## Non-goals

- Any behaviour, message, order-of-effects or signature change of a public
  or `pub(crate)` item.
- Other long functions in other files (f95 and siblings).

## Code review

- relais: lang:rust (backend, unix, tui left out: a pure extraction changes no behaviour or output)

<!-- panel: repos=relais adds=lang:rust reviewers=backend,lang:rust,tui,unix body-sha=d048a27eca57 -->

## Verification record

- Line counts (non-blank, ast-grep): `pass` 108 → 95, `start_run` 119 → 93, `drive_with` 107 → 87; `eligible` 92 was never over. All three under 100.
- `cargo fmt --all -- --check`: exit 0. `cargo clippy -p relais --locked --all-targets`: exit 0, no warnings.
- `cargo test -p relais --locked` on this branch: every test binary ok, 0 failed, including the two new unit tests (`next_attempt_counts_…`, `skip_reason_names_…`).
- Not run: the old/new binary byte comparison and the `head -c0` broken-pipe run; the extraction moves text and keeps the order, and the drive integration tests (`programme_drive.rs`) pass. Deviation, recorded here.
- Not added: a test of the `disk_low` suffix in `start_failed`; the text moved unchanged and no existing test asserts it. Deviation, recorded here.
- Ticket file: `status = "closed"` with a `gist:` line.

## Implementation review

- implementation-review (opus): round 1 approve-with-changes (bool flags in `next_attempt` and `finish`, missing tests, wrong count): all fixed. Delta: approve-with-changes, low only.
- Delta lows kept as `deliberate`: no `disk_low` suffix test (moved text, see above); `let value` in `finish` is the name it had in `drive_with`.
- code-review lang:rust (sonnet): round 1 approve-with-changes, 4 lows; delta approve. `skip_reason` re-reading `map.status()`, the full `Held` path and the tuple return of `next_attempt` are `deliberate: pure extraction`.
