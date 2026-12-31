---
status: active
branch: prog/follow-ups/acid-bugle-repair-red-main-test-ubuntu-latest-since-12d3551
repos: [relais]
adrs: []
ticket: relais:follow-ups/acid-bugle-repair-red-main-test-ubuntu-latest-since-12d3551
plan-id: p-01MB5AQBG83YPX9YGVDJCR25B6
---
# Drive tests wait for a written exit status

## Review panel

👉 **Decide:** none — approve if waiting for a written exit status, test-only, closes the race.
📍 relais · 1 phase · 510 words · next: Phase 1: commit, review, land. Panel: backend, lang:rust, tui, unix.
**Changed by review:** delay only the restarted session; call `record::read_exit`; timeout names counts.
**Verdicts:** 4 approve; 0 carried; words 440 → 510 (×1.16).

## Picture

```
 launch t3 again       its .exit file is created empty
     |                 old helper: counts the file  -> returns now
     v                 new helper: needs a status   -> waits
 fake session writes its brief, prints its result
     |
 its shell writes the status into .exit  <- the session has ended here
     |
 next pass: is t3's claim released?
   old: sometimes not yet -> "skipped t3 ... held by"  (the red test)
   new: always            -> "event held t3"
```

The helper's wait ends on the status line, not on the file: that is the
whole change.

## Goal

Get `test (ubuntu-latest)` on main back to green. It has failed on 4 of the
last 5 completed CI runs, always on one test:
`a_spent_run_restarts_on_its_branch_ahead_of_the_factory_and_is_judged_when_held_again`
(`crates/greenlift/tests/programme_drive.rs:5951`).

## Cause

`World::wait_for_results(n)` says it "waits until `count` launch results
exist and their sessions ended", but it counts `<launches>/*.exit` files.
The launcher creates every `.exit` file empty before the session starts
(`launch/claude_code.rs`, `spawn_detached`: "Created here, owner-only"). So
the helper returns once the 4th session has started, not once it has ended.
The drive reads a launch with no status as live (`record.rs`,
`read_exit(..).is_none()`). The test's next pass then finds t3's restarted
session still holding its claim, prints `skipped t3: … is held by <sid>
(0m old)`, and the `event held t3` assertion fails. On the loaded Ubuntu
runner the gap between the fake session writing its brief and its shell
writing the status is wide enough to lose this race most of the time.

## Change

1. `wait_for_results` counts only the `.exit` files that hold a parsed exit
   status, by calling `record::read_exit` itself, not a copy of it. This
   matches its doc comment. Its timeout panic names how many statuses were
   written, how many were expected, and the launches directory.
   Every caller waits for sessions that end; `crashed_world` and
   `end_the_rest`, which run long sessions (`FAKE_TICKETS`), wait only for
   the ones they have ended.
2. Show the race first: a temporary `sleep 2` in the fake's t3 branch, taken
   only when the brief holds `<previous-report>` (the restarted session),
   makes the test fail at `event held t3` with the old helper and pass with
   the new one. The sleep is not committed.

No product code changes.

## Non-goals

- The launcher keeps creating the `.exit` file before the session starts
  (owner-only mode); only the test helper reads it differently.

## Phases

- [ ] Phase 1: the helper and the ticket's Resolution:
  `crates/greenlift/tests/programme_drive.rs`,
  `docs/programmes/follow-ups/acid-bugle-repair-red-main-test-ubuntu-latest-since-12d3551.md`

## Verification

- Temporary delay on the restarted t3 session, old helper: the spent-run test
  is expected to fail at `event held t3`. Same delay, new helper: it passes.
- Delay removed: `cargo test -p greenlift --test programme_drive` reports no
  failed test and no "the fake sessions did not end" timeout.
- `cargo clippy -p greenlift --tests` is clean.
- After the merge, the CI run on main reads `test (ubuntu-latest)`
  `conclusion: success`.

## Code review

- relais: lang:rust (backend, unix, tui and architect left out: one test helper changes, no product code and no output)

## Full reviews (reference)

Round 1 (sonnet):
- backend, approve-with-changes (46k, 49 s): 1 medium. A delay in every t3
  session would fail earlier asserts; delay only the restarted one and record
  the old-helper failure. Accepted.
- lang:rust, approve-with-changes (47k, 63 s): 1 medium (same as backend#1),
  accepted; 1 low, call `record::read_exit` rather than copying it, accepted.
- tui, approve (20k, 15 s): 1 low, the timeout panic names the counts and the
  directory. Accepted.
- unix, approve (37k, 57 s): 1 low (same as rust#2), accepted; 1 low, name
  `crashed_world` and `end_the_rest`. Accepted.

Round 2 (resumed): backend, lang:rust, tui and unix approve, with every
round-1 finding resolved and none new.

codex: not run (ticket session in a drive).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=e4288a9115a3 -->
