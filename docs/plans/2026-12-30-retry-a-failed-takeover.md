---
status: done
branch: prog/fleet-orchestrator/murky-hearth-a-takeover-whose-launch-fails-is-retried-at-the
repos: [relais]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/murky-hearth-a-takeover-whose-launch-fails-is-retried-at-the
plan-id: p-01MB3PQB90KMQWBY3CJ7BY7R4H
---
# Retry a takeover whose launch failed

## Review panel

📍 relais · 2 phases · 1 release · 629 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 3 approve, 1 approve-with-changes; 2 carried; words 456 → 629 (×1.38).
👉 **Decide:** none — approve if restarting a never-ran parked branch beats a day's wait.
**Changed by review:** judgement-run loss and unretried cases stated; more negative tests.

## Picture

```
 row on the primary                      parked branch, next pass
 ------------------                      ------------------------
 node a, S1, hold lapsed            ->   taken over (today)
 claim granted, S1 cleared, launch fails
 node ?, no session, no live hold   ->   before: 24 h, then a judgement run
                                         after:  started again
```

The row a failed launch leaves names no session once its release is written, so the next pass starts the parked branch again.

## Goal

A takeover that was granted and whose launch then failed is tried again at the
next pass when the ticket has a pushed `prog/` branch, as it already is when
nothing was pushed (the frontier lists that one again).

## Non-goals

- A field on the primary's row, or any change to the shared-state client.
- A bound on repeated launch failures: a ticket with no branch has none either.
  A parked ticket whose launch always fails therefore no longer reaches the 24-hour
  judgement run; it shows as a `failed <id>: ...` line on each pass.
- The stranded rule for rows that still name a session, and local shared state
  (no rows). This includes a launch that never ran but left its session on the
  row: the drive killed (SIGINT, SIGTERM, SIGKILL) between the hand-over and the
  spawn, or a release the primary did not take. This node does not retry those
  at the next pass.

## Code review
- relais: backend, lang:rust

## Behaviour

1. A row whose record is `Running`, names no session and has no live hold is one
   whose start never ran: a takeover clears the session before it launches, and
   a launch that cannot spawn clears it too (`RowChange::ClearSession`,
   `ClusterFailed`). An ended session stays named on its row, so its report is
   never mistaken for this. One exception is accepted: when a hand-over is
   given back to a previous session (`Previous::TakeBack`), the row names no
   session although that one holds the claim; once its hold ends, the branch
   is started again.
2. A parked head on such a row joins the ready tickets, ranked with the resumed
   ones, and makes no stranded event, whichever node the row names. The same
   refusals as for a takeover apply: merged head, due later, blocker, wait, hold,
   event run at work.
3. This also covers a relaunch of this node's own that failed to spawn: it is
   retried at the next pass rather than a day later. A cluster launcher that
   cannot spawn is the exception: the row carries today's failed day, so only
   the Mac retries it before tomorrow UTC.

4. A retry that fails again closes nothing: the parked ticket ranks first, so
   closing its map for the pass (what any other failed launch does) would let one
   ticket that always fails hold its siblings back for good. Found by the
   implementation review.
5. A real pass says `its recorded start never ran, starting from its branch`
   for such a ticket, and a dry run says it would.

## Phases

- [x] Phase 1 — `tick::start_never_ran` beside `open_to_takeover`, used by
  `starts_parked` (then named `takes_over_parked`) (its doc comment, and the one at its call in
  `drive/read.rs`, updated to cover a start that never ran), with a unit test
  that fails without it:
  `crates/greenlift/src/shared_state/tick.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`,
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`
- [x] Phase 2 — docs, the release note and the ticket's Resolution:
  `docs/shared-state.md`, `features/share-state-between-nodes.md`, `features/work-programme-tickets.md`,
  `changes/retry-a-failed-takeover.md`,
  `docs/programmes/fleet-orchestrator/murky-hearth-a-takeover-whose-launch-fails-is-retried-at-the.md`

## Verification

- `cargo test -p greenlift --bin greenlift drive::fleet` → the new test fails
  without the change in `fleet.rs` and passes with it. It drives both failure
  points: after the claim cleared the old session, and after the hand-over wrote
  the new one; it covers a row naming this node as well as a peer; and it
  refuses a row with a live hold, and a sessionless row that is not `Running`.
- `cargo test -p greenlift` → green.

Actual, 2026-12-30:

- `cargo test -p greenlift --lib --bin greenlift --test fleet_takeover` → passed
  (548 s).
- Input: a walk over `t1` (a parked restart whose launch exits 1) and `t3`.
  Expected: both launched, `t1`'s claim released. Actual: so. With the new arm in
  `drive/queue.rs` disabled, only `t1` was launched and the test failed.
- With the never-ran condition removed from `drive/fleet.rs`,
  `a_parked_branch_whose_start_never_ran_is_started_again` failed
  (`(false, false, 1)` for `(true, true, 0)`).
- `cargo test -p greenlift` in one go did not finish within the 20-minute tool
  limit, so it ran in two halves: `--lib --bin greenlift`, and
  `--test '*' --no-fail-fast`, so every target ran. The second failed once, on `only_the_head_functions_spell_a_drive_head` (the
  new line was not built by a head function); after the fix,
  `--test programme_drive` passed (120 tests) and clippy was clean.
- No run against a live shared primary: the public build has no client for one.

## Rollback

Revert the pull request: the ticket goes back to the 24-hour parked rule.
Nothing on disk or on the primary changes shape.

## Decision log

- 2026-12-30 — read the never-ran state from the row as it is, rather than
  adding a "takeover pending" field: no schema or client change.
  decided-by: agent (ADR-0080)
- 2026-12-30 — held: relais run `run-663db10dea7d0-13d13` ended `failed`. Its
  `cargo-test` gate failed on each attempt on a different test the change does not
  touch: `a_work_stop_counts_a_gated_workers_time_under_workers`, then
  `closing_the_terminal_ends_the_viewer_within_a_second`. The new test passed in
  attempt 2. Next: run the gates on a quieter host, then the implementation
  review and the pull request.

- 2026-12-30 — relaunched: a failed retry no longer closes its map (finding of
  the backend profile), rather than counting retries in the programme's store:
  the retry rate is one a pass, as for a ticket with no branch, and the
  `holds-until:` comment in `drive/fleet.rs` names the ceiling.
  decided-by: agent (ADR-0080)

## Full reviews (reference)

- backend: approve-with-changes, 4 findings (63k, 84 s); delta approve-with-changes, 1 low, task scope (54k, 80 s).
- lang:rust: approve-with-changes, 4 findings (55k, 65 s); delta approve (40k, 29 s).
- tui: approve-with-changes, 2 findings (43k, 31 s); delta approve, 1 low, printed line is `failed <id>:` (25k, 24 s).
- unix: approve-with-changes, 1 finding (66k, 67 s); delta approve (11k, 6 s).
- codex: approve, no findings.

## Implementation review

- implementation-review (opus): approve-with-changes; open: actual results, ticket Resolution, `holds-until:` marker, feature rule (123k, 74 s).
- backend (sonnet): approve-with-changes; open, high: a parked launch that always fails may end its map's walk (99k, 265 s).
- lang:rust (sonnet): approve-with-changes; open, low: names say takeover; "live hold" written thrice (49k, 23 s).
- Fixed on relaunch: the map stall, the reason line, the `holds-until:` comment,
  the names, one `live_hold`, the feature rule, the actual results and the
  Resolution.
- Delta (tree 41c32c553b9f): backend approve; lang:rust approve;
  implementation-review approve-with-changes (flag argument, actual results,
  stale plan, one name, one feature line), all fixed.
- Confirming Delta (tree 895b9f2c6059): implementation-review
  approve-with-changes, 2 plan lines fixed, and:
  deliberate: after the last Delta — no test asserts the real-pass wording of
  `say_restart`; the dry-run test covers the same predicate.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=3e455b2ae53d -->
