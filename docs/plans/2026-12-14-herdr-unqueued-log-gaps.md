---
status: done
branch: prog/follow-ups/f173-herdr-unqueued-log-gaps
repos: [relais]
ticket: relais:follow-ups/f173-herdr-unqueued-log-gaps
plan-id: p-01M9V3CX2W4JWMBQKC859DZK8X
---
# The herdr could-not-queue line covers its gaps

## Review panel

none — approve if one log line per unqueued path is enough.
📍 relais · 1 phase · next: Phase 1. Panel: backend, rust, tui, unix (sonnet).
**Changed by review:** named tests, `utc_stamp` test, two non-goals.
**Verdicts:** 4 approve-with-changes; 0 carried.

## Picture

```
queue write fails --+
current_exe() fails +--> note_unqueued --> actions.log
  (now logged)           "could not queue; <ticket> ..."
six stamp copies ------> one utc_stamp
```

The picture shows every path that ends in the one line, now with the exe failure and the file path.

## Goal

f141 logs a failed queue write. Four gaps were left; all four change:

1. `current_exe()` failing on a skipped launch queued and logged nothing. It now logs `could not queue; <ticket> gets no pane (current executable: <error>)` (`queue_launch` in `crates/relais/src/cli/programme/launch.rs`).
2. The failed-herdr-call path and the drain loop's re-queue path get a test each.
3. `queue_pending` prefixes its error with the queue file's path.
4. One `utc_stamp` in `crates/relais/src/programme/watch/resume.rs` replaces the six copies of the `%Y-%m-%dT%H:%M:%SZ` formatting in `crates/relais/src/programme/herdr.rs`, `crates/relais/src/programme/watch/resume.rs` and `crates/relais/src/programme/watch/roots.rs`. Output is identical.

## Phases

### Phase 1: the four gaps

- In `crates/relais/src/cli/programme/launch.rs`: `queue_launch`, and the tests.
- In `crates/relais/src/programme/herdr.rs`: the path in the error, `utc_stamp` calls.
- In `crates/relais/src/programme/watch/resume.rs` and `crates/relais/src/programme/watch/roots.rs`: `utc_stamp`.
- Close `docs/programmes/follow-ups/f173-herdr-unqueued-log-gaps.md`.

## Verification

- `cargo test -p relais --bin relais -- unqueued queued_pane failed_herdr unnamed_exec` → "5 passed", 0 failed: the four new tests (`an_unnamed_executable_is_logged_with_its_ticket`, `the_unqueued_error_names_the_queue_file`, `a_failed_herdr_call_whose_queue_write_fails_is_logged_with_its_ticket`, `a_queued_pane_that_cannot_be_requeued_is_logged_with_its_ticket`) and the f141 `a_refused_queued_pane_stays_queued_and_the_launch_is_not`. Each new test asserts its log line or error text.
- `cargo test -p relais --lib -- utc_stamp` → 1 passed (`utc_stamp_is_the_watch_log_time`): it pins `utc_stamp(0)` to `1970-01-01T00:00:00Z` and `utc_stamp(i64::MAX)` to its Unix-seconds fallback.
- The golden watch-log tests in `crates/relais/src/programme/watch/` stay green: `cargo test -p relais --lib -- watch::` → 37 passed, 0 failed (observed before the last review fixes; stamp text unchanged).
- Observed after the review fixes: the five-test filter → 5 passed; `utc_stamp` → 1 passed.

## Non-goals

- No remediation text is added to the line: the path is the actionable part.
- `note_unqueued` writes only to `actions.log`, never to stderr.
- A `current_exe()` failure on the open path is the herdr cause and also logs the could-not-queue line (one `current_exe()` call, shared); no test pins that pair.

## Code review

- relais: backend, lang:rust

## Full reviews (reference)

Round 1: backend, lang:rust, tui, unix: approve-with-changes, all applied. Round 2: backend approve-with-changes, two low findings carried into implementation (own command for the `utc_stamp` test; runner copies of the format are out of scope).

## Decision log

- 2026-12-14: round-2 body edits after the panel (non-goal wording, verification commands) carry its two low findings; the body-sha below is the reviewed one.

## Implementation review

- implementation-review: round 1 approve-with-changes, delta approve-with-changes; `current_exe` shared, test order fixed, plan text and commands fixed.
- backend: approve-with-changes, then approve; double `current_exe()` fixed, paths quoted.
- lang:rust: approve-with-changes twice; test order and signature fixed; `deliberate: doc line rewrap and String error type left (log-only)`.
- drift: `deliberate: model-right, the could-not-queue line is a log line, not a feature rule`.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=5c37cf0a3f2d -->
