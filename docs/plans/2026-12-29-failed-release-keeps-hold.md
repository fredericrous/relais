---
status: done
branch: prog/fleet-orchestrator/frugal-ermine-a-failed-release-keeps-the-pass-s-hold
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/frugal-ermine-a-failed-release-keeps-the-pass-s-hold
plan-id: p-01MB0WKKVKPFZ6BAJE2W4YXNZW
---
# Failed release keeps hold

## Review panel

👉 **Decide:** none: approve if keeping the ticket as running until the hold ends is right.
**Changed by review:** no event while the hold is kept; both warnings are read; a failed release no longer extends the hold.
📍 relais · 1 phase · 1205 words · next: Phase 1: tests, then the fix. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** backend approve on the final body, 3 approve-with-changes; codex approve-with-changes; 1 carried; words 702 → 1205 (×1.72, defects only).
📄 Full reviews: [reviews](2026-12-29-failed-release-keeps-hold.reviews.md)

## Picture

```
 a pass finds session s1 ended, the primary's row still holds t1 for s1

 programme release      today                        after
 exit 0, no warning     hold cleared, t1 free        same
 exit 0, warning        hold cleared, warning lost   hold kept, one line
 exit not 0, no answer  hold cleared, one line       hold kept, one line

 hold kept = t1 counts as running: no start, no event, next pass retries
```

The last two rows change: a release that failed leaves the hold in the pass.

## Goal

A drive pass that could not give an ended session's hold back keeps that hold
in memory, so it does not take the ticket for free while the primary still
holds it, and it says the failure once in each pass.

`programme release` fails in two ways. It exits non-zero (or cannot be run, or
reaches its wall), or it deletes the claim file, exits 0 and only warns on
stderr that the primary did not take the hold back. The drive reads neither
before it clears the hold, and the warning of the second is lost.

## Non-goals

- The exit code of `programme release`: a failed give-back is reported beside
  the local answer and never replaces it (a Rule of `share-state-between-nodes`).
- A claim that stays live after a release that succeeded: ticket `lazy-cactus`.
- The `claim released` line of a launch that reached its wall
  (`settle_timed_out`): the claim file it names was released.
- Trying the release again in the same pass: the next pass does.

## Code review
- relais: backend, lang:rust (unix, tui left out: one existing failure line covers one more case)

## Behaviour

- When the release of an ended session fails in either way, the pass prints
  one line, `could not release <id>: <why>`, counted as a failure of the pass.
  `<why>` is the warning without its `greenlift: warning: ` head, or the first
  line of the failed command as today. On exit 0 every stderr line is searched
  for that warning, and other stderr output is no failure.
- While that hold is live on the primary, the pass keeps it and treats the
  session as still under way: the ticket counts as running, so nothing is
  claimed or launched for it, and no event is made of the session's end (its
  model run could only relaunch into the kept hold).
- The next pass reads the hold again and tries the release again. Once it
  works, or the hold has lapsed (30 minutes at most), the end is read as today
  and its event is made.
- A release that changes nothing on the row no longer extends the hold before it
  gives it back, so failed attempts do not postpone the lapse, and a lapsed hold
  is not revived. Today each attempt resumes the lease for a full 30 minutes.
- With no live hold of the session on the primary, and under a local state, a
  failed release changes nothing else: the event is made as today.
- A release that works clears the hold, under a task grant too, where the hold
  stays with the task.
- The other releases of a pass (a claim it did not launch, a cluster start that
  found no actor) print the same line when only the primary's half failed.

## Features

- `share-state-between-nodes`: a new Rule, that a pass whose release failed
  keeps the ticket as held, says so, and tries again at the next pass.

## Phases

- [x] Phase 1: tests first, then the fix. The head
  `greenlift: warning: could not give back the shared hold` becomes one constant
  that both warnings of `hold.rs` print (`release_state`, "…: <error>", and
  `give_back_shared`, "… of <session>") and the drive looks for (as
  `COULD_NOT_START` is); `release` answers whether it worked; `read_launches`
  calls `note_released` only then. On a failure, when the row's hold is the
  session's and has not expired (`holds_row` now asks both), the ticket joins
  `running` and the loop goes to the next row: no renewal (the hold must be able
  to lapse), nothing in `over` or `ended`, no event. Otherwise it goes on as today. `tick::release` with
  `RowChange::Keep` gives back the row's own epoch without `resume`; a
  `LeaseLost` there reads the row again: still the session's under a newer
  epoch is the error, anything else (lapsed, taken) is `NotHeld`. The changes
  that write the row still resume first:
  `crates/greenlift/src/shared_state/tick.rs`,
  `crates/greenlift/tests/fleet_claim.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/hold.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`,
  `features/share-state-between-nodes.md`, `docs/shared-state.md`,
  `changes/failed-release-keeps-hold.md`,
  `docs/programmes/fleet-orchestrator/frugal-ermine-a-failed-release-keeps-the-pass-s-hold.md`

## Decision log

- 2026-12-29: the end of the session is read again rather than its event kept
  aside: the next pass does it all from the listing, with nothing to store.
- 2026-12-29: the drive reads the warning rather than the row again. A second
  read costs a call per ended session, and one that fails takes the whole fleet
  as down; the drive runs its own binary, so the text cannot drift from the
  constant.
- 2026-12-29: the final review (Codex) found that each attempt extended the
  hold it failed to give back; `tick::release` joined the phase for that.

## Verification

- Phase 1, exit 1: on a `FakeState`, `mac` holds `t1` for the ended `s1` with no
  claim file, and `release` answers exit 1 → after `read_launches` the row still
  holds `s1`, `t1` is still running, and the report has exactly one
  `could not release t1` line → observed: `could not release t1: greenlift: no`,
  1 failure, 0 events, the hold still `s1`'s
- Phase 1, exit 0 with the warning, after an unrelated stderr line → the same,
  and the line gives the reason; the fake's stderr is what `give_back_shared`
  returns on a failing `FakeState`, not a typed copy → observed: hold kept, the
  line ends with that warning's own text
- Phase 1, exit 0 with the `release_state` warning → the hold stays; with only
  an unrelated `greenlift: warning: ` line → cleared, no failure → observed: kept
  with 1 line; cleared with 0 lines, 0 failures and 1 event
- Phase 1, walk: `s1`'s claim file is there at the read, the release deletes it
  and fails the give-back, then a whole pass and its walk → no claim, launch or
  event of `t1`; the next pass, with releases working → the hold is gone and
  the event of `s1`'s end is made once → observed: 1 session, no claim file and
  0 events after the first pass; no hold and 1 event after the second
- Phase 1, lapse: `give_back_shared` fails on successive passes as the clock
  advances → the expiry never moves and no claim, launch or event comes before
  it; past it the event is made once, the hold not revived → observed: the same
  expiry after 10 and 20 minutes, then 1 event and the expiry unchanged
- Phase 1, `tick::release` with `Keep` in `fleet_claim.rs`: a refused give-back
  leaves the expiry as it was; a lapsed hold, or one another holder took, →
  `NotHeld` and the row unchanged; a task's hold stays the task's → observed with
  `cargo test -p greenlift --features conformance --test fleet_claim`: 26 passed
- Phase 1, no live hold: under a local state, `release` of a claim `s1` holds
  answers exit 1 → one `could not release t1` line, `t1` is not running, and
  the event of `s1`'s end is made → observed: 1 line, 1 event, not running
- Phase 1, the tests before the fix → they fail on the cleared hold → observed
  with each half of the fix switched off: 4 drive tests and 4 of `fleet_claim`
  fail, the others pass
- Phase 1, the release that works:
  `a_session_that_ended_before_its_renewal_is_released` still passes, and under a
  task scope the pass's hold is cleared → observed: cleared in the pass, still
  `scope-1`'s on the row, 0 failures

## Outcome

A pass whose release of an ended session failed keeps the live hold, counts the
ticket as running and says so once; the next pass tries again. A release that
writes nothing no longer extends the lease. Seen on a `FakeState` only. Built by
relais run `run-663c51fb34576-618c` (accepted, the full suite included).

## Implementation review

- implementation-review (opus): approve-with-changes; plan status and the Verification results fixed here; 109k tokens, 93 s.
- code-review-backend (sonnet): approve; 96k tokens, 99 s.
- code-review-language, rust (sonnet): approve-with-changes; 67k tokens, 104 s. deliberate: the repeated warning head is held by a test on the exact line; `bool` matches `release_claim`.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=1cfe9cc098a8 -->
