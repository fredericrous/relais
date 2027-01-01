---
status: done
branch: prog/fleet-orchestrator/mighty-elder-a-drive-dry-run-says-held-on-the-primary-for-a-t
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/mighty-elder-a-drive-dry-run-says-held-on-the-primary-for-a-t
plan-id: p-01MB74VEE7P7KKZF43S1YRYE15
---
# A dry run reads an ended session's hold as given back

## Review panel

📍 relais · 1 phase · 463 words · next: Phase 1: fix, test, PR. Panel: backend, lang:rust, tui, unix, codex.
**Verdicts:** 4 approve; 0 carried; words 418 → 463 (×1.11).
👉 **Decide:** none — approve if a dry run should assume the release succeeds.
**Changed by review:** the test now sets its fixture explicitly and checks nothing is released or written.

## Picture

```
 t1: session ended, its hold still live on the primary

 real pass    releases the hold  -> row has none  -> t1 starts
 dry run now  skips the release  -> row keeps it  -> "held on the primary"
 dry run fix  clears it in memory only            -> "would launch t1"
```

The dry run's copy of the row loses the hold; the primary keeps it.

## Goal

`greenlift programme drive --dry-run` says what the real pass would do for a
ticket whose ended session still holds it on the primary. Today it prints
`salvage t1: starts from its branch when a place is free` and then
`idle: 1 ready, held on the primary`, while the real pass starts t1.

## Cause

`Pass::read_launches` (`crates/greenlift/src/cli/programme/drive/read.rs`)
releases an ended launch's hold only when `!self.dry_run`. The release is also
what clears the hold on the pass's in-memory row (`note_released`). So in a
dry run the row keeps the hold, `tick::start_bar` answers `Bar::Held`, and
`turn_of` waits the ticket as `held on the primary`.

## Change

1. In `read_launches`, a dry run whose ended launch `held_on_primary` calls
   `self.note_released(&row.ticket)` and calls no release: the primary, the
   claim files and the store are not written. `unstarted` rows stay as today.
2. A regression test in `drive/fleet/tests.rs`: an ended session with a live
   hold on the fake primary and an unmerged `prog/p/t1` branch, walked by a
   dry run (`fleet.setup.dry_run = true`; `pass.parked` set to a `RefHead`
   with `merged: false` before `prepare_and_start`, since no git ref fills it
   in the fixture). It asserts that the pass says `salvage t1:` and
   `would launch t1`, that neither the report's summary nor any line says
   `held on the primary`, that no `programme release` call was made, and that
   afterwards the fake primary still records the hold, `s1`'s claim file
   remains and no `events.json` was written. It must fail without change 1.
3. One sentence in `features/share-state-between-nodes.md`: a dry run reads an
   ended session's hold as the real pass would give it back.
4. A change fragment (`amont changelog new`).

## Non-goals

- A dry run does not predict a release the primary would refuse.
- No change to the live pass, to `start_bar` or to the wording of the waits.

## Code review
- relais: backend, lang:rust (unix, tui left out: no output wording or command change)

## Phases

- [x] Phase 1 — fix, test, PR: `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`,
  `features/share-state-between-nodes.md`, `changes/dry-run-salvaged-hold.md`

## Verification

| check | expected |
|---|---|
| `cargo test -p greenlift --bin greenlift drive::fleet` | passes, new test included |
| the new test with change 1 reverted | fails on `held on the primary` or a missing `would launch t1` |
| `make check` | passes |

## Outcome

| check | observed |
|---|---|
| `cargo test -p greenlift --bin greenlift drive::fleet` | 64 passed, 0 failed, new test included |
| the new test with change 1 disabled | failed on its `would launch t1` assertion |
| `make check` (with `GREENSPOTTER_VERSION` set to the installed 0.25.0; the Makefile pins 0.24.0) | Rust tests: no failure; msrv built; one plugin test (`tailRows`, 5 s timeout) failed under load, which stopped the run |
| `make plugin` alone, then `make lint GREENSPOTTER_VERSION="greenspotter 0.25.0"` alone, before the last rebase | 682 passed, 0 failed; lint exit 0 |

## Implementation review

- implementation-review (opus): approve-with-changes, 3 findings; 113k, 49 s. Fixed: `make check` recorded; status done.
- deliberate: no run of the real command; the public binary has no primary client, so it needs a private build writing test rows to the deployed primary. The test drives the real `read_launches` and walk; the live run, and the `tailRows` and terminal-close timing flakes under load, are listed as leftovers in the session report: a ticket session files no ticket, the fold does.
- delta after rebase (opus): approve-with-changes, wording and citations, applied here.
- backend (sonnet): approve; 65k, 34 s. lang:rust (sonnet): approve; 67k, 74 s.

## Handoff

2027-01-01, held, no PR opened: `run-663f5f5c46f0a-27eb` ended
`blocked (env_missing)` on the terminal-close timing test, and a ticket
session reports a run that is not accepted as held. The change is complete,
reviewed and pushed. Next: open the PR from this branch and merge on green.

## Full reviews (reference)

Round 1: backend approve-with-changes (51k, 67 s), one medium: the test could
not catch a dry run that releases. lang:rust approve-with-changes (72k, 128 s),
test setup and assertions. tui approve (45k, 34 s). unix approve-with-changes
(35k, 27 s), one low: nothing-written checks. All accepted into change 2.
Round 2: backend, lang:rust, tui, unix approve; all resolved.
Codex: approve, no findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=365d5d266d00 -->
