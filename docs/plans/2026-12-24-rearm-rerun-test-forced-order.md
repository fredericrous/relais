---
status: done
branch: prog/follow-ups/nomad-lava-the-rearm-rerun-drive-test-is-flaky-under-load
repos: [relais]
adrs: []
ticket: relais:follow-ups/nomad-lava-the-rearm-rerun-drive-test-is-flaky-under-load
plan-id: p-01MAKZQZW4B4VN158ZZFCMGDX0
---
# Rearm rerun test forces its order

## Review panel
👉 **Decide:** none — approved by the programme's approval (ticket session).
📍 relais · 1 phase · next: nothing, done. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** a gate that gives up fails loudly; page counts asserted before `emitted`; load baseline.
**Verdicts:** 4 approve after the delta; 0 carried; words 441 → 540 (×1.22); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-24-rearm-rerun-test-forced-order.reviews.md)

## Picture

```
one drive pass    start_run (detached) --> settle: alive? --yes--> no page
                        |                          |
                        v                          no --> page (correct)
fake claude today       ends at once: either answer, by luck
fake claude after       waits for a gate file: alive until the test opens it
```

The fake run used to race the pass that started it; now the test decides when it ends.

## Goal
`a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun` gives the
same verdict on an idle and on a loaded host, and fails when the held event is
paged twice.

Cause: a drive pass starts the rerun detached, then calls `settle`, which pages
a held ticket whose run is over. The fake `claude` ends at once, so on a loaded
host it can be over before `settle` looks. The page is then right: the run has
ended and the ticket is still held. The test asserts too much.

## Non-goals
No change to the drive: `settle` may page a run that ended within the pass. No
change to the other tests that use the fake `claude`.

## Code review
- relais: backend, lang:rust, unix (tui left out: no output changes)

## Behaviour
Nothing a person sees changes. In the test:
1. the fake model run, when `FAKE_GATE` names a file, waits until that file
   exists, then answers. The wait is bounded (60 s) and ends when the scratch
   directory is gone, so a failed test leaves no process. When it gives up, it
   names `FAKE_GATE` on stderr and exits non-zero, with no answer;
2. the pass that starts the rerun writes no `ticket_held` for the event, since
   the run is alive;
3. the test asserts that the run has not ended, opens the gate, and waits for
   an exit file that reads `0`; the next pass writes exactly one;
4. a third pass writes no other. The page counts are asserted before the
   entry's `emitted` flag, so a double page fails on the count.

## Phases
- [x] Phase 1 — gate the fake run, and count the pages after each of the three
  passes: `crates/relais/tests/programme_drive.rs`

## Decision log
- 2026-12-24 — fix the test, not the drive, because paging an ended, still held
  run at once is what `settle` is for; waiting a pass would only delay the page.
  decided-by: agent (ADR-0080)

## Verification
- Cause: old test, with a temporary 2 s sleep before `settle` in
  `drive/steps.rs` → red every run with `left: 1, right: 0` → red 2 of 2, at line 1311 with that message
- New test, same sleep → green → green, 1 run
- Old test under 24 busy loops on 12 cores (killed by a `trap`) → the red count,
  as a baseline → 0 red of 12: load alone does not show it here, the sleep does
- New test, 20 runs in a row under the same load → 20 pass → 20 of 20,
  58 to 78 s each
- Longest pass that starts the rerun under that load, against the 60 s bound →
  5.4 s, the longest of 3 runs
- New test, `entry.emitted = true` removed from `settle` → red on the count
  after the third pass, `left: 2, right: 1` → red at line 1331 with
  those values
- New test, the `alive` skip removed from `settle` → red, paged early → red at
  line 1319, `left: 1, right: 0`

## Outcome
The test decides when its fake rerun ends, and checks that the event is paged
once over three passes. The drive is unchanged. Load alone did not turn the old
test red here (0 of 12), so the forced sleep is what proves the cause.

## Implementation review
- implementation-review (opus): approve-with-changes; both findings (results not recorded, plan left open) fixed in this commit. 94k, 36 s.
- backend (sonnet): approve-with-changes; the 5.4 s is now recorded. No 5 full-suite runs, deliberate: 60 s is 11 times it. 63k, 41 s.
- lang:rust (sonnet): approve, no finding. 53k, 18 s.
- unix (sonnet): approve, no finding. 45k, 17 s.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=430f5470994c -->
