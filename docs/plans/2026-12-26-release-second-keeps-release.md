---
status: active
branch: prog/follow-ups/sparse-globe-repair-red-main-test-ubuntu-latest-since-4f3f07e
repos: [relais]
adrs: []
ticket: relais:follow-ups/sparse-globe-repair-red-main-test-ubuntu-latest-since-4f3f07e
plan-id: p-01MAT3TAVBNASZ7V7Y2C4YXG9E
---
# A release survives its own second

## Review panel
👉 **Decide:** none — approved by the programme's approval (ticket session).
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** clear only an existing release; a concrete same-second pass test; doc wording updated.
**Verdicts:** 3 approve, 1 approve-with-changes; 2 carried; words 386 → 484 (×1.25); remove 0, merge 0. codex: skipped for a two-file fix.

## Picture

```
launch of t1 (held)   rearm --held       next pass
      |  same second      |                  |
------+-------------------+------------------+---->
before: launched_at >= released  -> "the restart" -> release dropped (lost)
after:  the launch has an event  -> old launch     -> release kept
```

The next pass now keeps the release, because the launch it reads already has an event.

## Goal
`test (ubuntu-latest)` stops failing on
`a_released_parked_ticket_starts_on_its_due_date_not_before`, and a person's
`rearm --held` is never lost when it lands in the second the held launch
started.

Cause (run 51941504590, job 160593063239: `assertion failed:
store_of(&state_dir)["released"]["t1"].is_i64()`, `programme_drive.rs:1641`):
launches and releases are dated in whole Unix seconds, and
`Pass::read_launches` reads any launch with `launched_at >= released` as the
ticket's next start. The test launches t1, holds it and releases it fast
enough that all can share one second.

## Non-goals
- No change to the stored format of `events.json` or of launch records.
- The other red legs of later runs (windows, macos-15-intel).

## Code review
- relais: backend, lang:rust (unix, tui left out: no output or command change)

## Behaviour
- A launch dated in the release's second is covered by the release when the
  store already holds an event for its session: it ended and was judged
  before the release. The release stays.
- A launch in that second with no event is the ticket's next start, as
  before, and clears the release.
- Earlier and later launches behave as before.

## Phases
- [x] Phase 1: `Store::covers` takes the launch's session and decides both
  questions; `read_launches` clears the release for a timed launch that is
  not covered, only when the ticket has one (`covers` is also false with no
  release: set `cleared` from what `released.remove` returns, so a pass with
  no release does not rewrite `events.json`). Tests: the store case in
  `crates/greenlift-programme/src/programme/drive.rs`, and a pass test with a
  launch in the release second beside the release tests in
  `crates/greenlift/src/cli/programme/drive.rs` (`released_hold()`, the
  `HELD_S1` row with `launched_at` 500, live, launch code 1: assert t1 is
  launched, no event is pending, and the release is still in the store and on
  disk). Code:
  `crates/greenlift-programme/src/programme/drive/store.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`. Note:
  `changes/release-in-the-launch-second.md`. Update the "started before the
  release" wording to match: the `released` and `covers` docs in `store.rs`,
  the comment in `read_launches`, and the store test's name and its
  second-500 message (assert both with and without an event for the session).

## Decision log
- 2026-12-26 — compare by session, not by finer timestamps: milliseconds
  would change the launch record and the store, read by older binaries.
- 2026-12-26 — the fix lands under this repair ticket although
  `hushy-mural` names the same flake: main cannot stay green without it.

## Verification
- New pass test on the old `store.rs` and `read.rs` → should fail → failed
  (`a_held_launch_in_the_release_second_keeps_the_release`, first assertion).
- Same test and the other release tests with the fix → should pass → 18 passed
  (greenlift bin), 5 passed (greenlift lib).
- `a_released_parked_ticket_starts_on_its_due_date_not_before`, 50 runs in a
  row under load → all pass → 35 then 15 passed, load averages 5 to 13.
- relais run `run-663901d4df937-3a5f` → accepted → `blocked`
  (`baseline_unrunnable`): `closing_the_terminal_ends_the_viewer_within_a_second`
  (`programme_graph_tty.rs:320`) failed on the candidate, and the same command
  passed the 1800 s wall limit on the base. The ticket is held on it; no pull
  request is open.

## Implementation review
- implementation-review: approve-with-changes, then delta approve-with-changes; plan rows recorded here, doc wording fixed.
- backend: approve. lang:rust: approve-with-changes, both findings fixed, delta approve.

## Full reviews (reference)

- backend (round 1, approve-with-changes; 46k, 74 s): both findings duplicated lang:rust, resolved in round 2.
- lang:rust (round 1 approve-with-changes, round 2 approve; 47k, 65 s): 3 findings applied.
- tui, unix (approve both rounds).
- Carried into implementation (backend round 2): seed `events.json` through `release_pass`'s `prepare` in the new pass test, since a failed launch writes nothing; use `cleared |= released.remove(..).is_some()`.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=90c9d406954f -->
