---
status: open
branch: prog/follow-ups/f141-herdr-pending-write-failure-unlogged
repos: [relais]
ticket: relais:follow-ups/f141-herdr-pending-write-failure-unlogged
plan-id: p-01M9T17KSVNTAYF9SH5Q6TA2JW
---
# A herdr-pending write that fails is logged

## Review panel

none — approve if a logged, best-effort line for a failed queue write is enough.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, rust, architect, po, tui, unix (sonnet).
**Changed by review:** failed-open wording, `now` passed through, Verification section.
**Verdicts:** 6 approve-with-changes; 6 carried (stderr fallback, path in line, drain dedupe, extra tests, shared log helper, exe-failure gap).

## Goal

A launch that herdr skips (or whose herdr call fails) is queued in
`<watch>/herdr-pending`. When that write fails (a full disk, a permission),
nothing was logged: the launch gets no pane and the person has no line saying
so. Decision: the failure logs one watch-log line naming the ticket and the
error, `<ts> - herdr: could not queue; <ticket> gets no pane (<error>) tickets=-`, the
error flattened to one line. The launch still never fails for it. The line is
best-effort: if the watch log itself is unwritable, it is lost too.

## Approach

- `herdr.rs`: `queue_pending` returns `Result<(), String>` (the error text);
  new `note_unqueued(watch_dir, ticket, error, now)` appends the line, like
  `note_skipped`.
- `launch.rs` `open_pane_for`: the skip branch logs `note_skipped` on success and
  `note_unqueued` on error; the failed-open branch logs only `note_unqueued` on
  error (`note_cause` already logs the open failure). Re-queued entries of the
  drain loop log it too, naming their own pane, one line per entry (at most 12,
  accepted). `queue_or_note` takes the tick's `now`.
- Test: a `herdr-pending` that is a directory cannot be written; a launch
  skipped by a stamp then leaves the `could not queue` line naming the ticket.

## Verification

- `herdr-pending` made a directory, skip stamp set, launch of t07 → the watch
  log gains `herdr: could not queue; t07 gets no pane (...)`, no `gets its
  pane` line, launch unaffected (test above, passing).
- Writable queue → `skipped;` line as before (`a_skipped_launch_is_logged...`).
- The failed-open and drain branches share `queue_or_note` and are not tested
  apart.

## Phase 1: log the failure

Log the failure: `crates/relais/src/programme/herdr.rs`, `crates/relais/src/cli/programme/launch.rs`, with the test; close `docs/programmes/follow-ups/f141-herdr-pending-write-failure-unlogged.md`.

## Code review

- relais: backend, lang:rust

## Full reviews (reference)

All six: approve-with-changes, low/medium findings only; recorded above.

<!-- panel: repos=relais -->
