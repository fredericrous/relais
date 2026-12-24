---
status: done
branch: prog/follow-ups/blond-plaza-a-released-ticket-on-a-branch-ignores-its-due-da
repos: [relais]
adrs: []
ticket: relais:follow-ups/blond-plaza-a-released-ticket-on-a-branch-ignores-its-due-da
plan-id: p-01MAJPDH21XJMYQ5TZJ6A774WK
---
# Released ticket waits for its due date

## Review panel
👉 **Decide:** none — approved by the programme's approval (ticket session).
📍 relais · 1 phase · next: nothing, done. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** a binary test covers the `due` wiring; one `today` per pass; `rearm` wording qualified.
**Verdicts:** 3 approve, 1 approve-with-changes; 1 carried; words 425 → 541 (×1.27); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-24-released-ticket-waits-due-date.reviews.md)

## Picture

```
rearm --held, prog/ branch parked, due in the future

before   release --> read_stranded --> ready --> launched today
after    release --> read_stranded --> due later? --yes--> release kept
                                            |
                                            no --> ready --> launched
```

A released ticket used to start at once from its parked branch; now it keeps its release and starts on its due date.

## Goal
A ticket released with `rearm --held` whose `prog/` branch is parked no
longer starts before its `due` date. The release stays recorded, and the
first pass on or after that date starts the ticket.

## Non-goals
- A budget relaunch of a ticket whose `due` moved later: another path.
- `rearm` reading the ticket's `due`: its wording is qualified for every ticket
  instead; exit codes and the JSON `state` keys stay.
- Whether an unreleased parked ticket due later makes a stranded event.

## Code review
- relais: backend, lang:rust (unix, tui left out: dry-run and release wording only, no command, flag or exit code)

## Behaviour
- Drive pass, released and parked ticket, `due` after today (local date, as
  `read_frontier` reads it): not in `ready`, not launched, no stranded event,
  release kept in `events.json`. With nothing else live the map can read as
  drained, as it does for an unparked ticket due later.
- Same ticket, `due` today or earlier, or no `due`: launched as before, and
  the launch clears the release.
- `drive --dry-run` says `released <id>: waits until due <YYYY-MM-DD>` for a
  released ticket due later, parked or not, in place of today's
  `not startable` line, then the indented line
  `  starts then unless blocked, closed, or held in its Handoff`. A judgement
  run under way still prints only its own line.
- `rearm --held`'s result line and stderr summary, the `--rerun` refusal for a
  released ticket, the `rearm` help and the programme skill say the next pass
  starts the ticket "once it is due".

## Features
- `features/work-programme-tickets.md`: the Rule on a ticket released with
  `rearm --held` adds that one due later keeps its release until that date.

## Phases
- [x] Phase 1 — `Pass` gets one field `dues`: the pass's local `today` (not
  the budget's UTC `day`) and each open ticket's `due`, filled in `pass` from
  the loaded tickets, with `later(id)` giving a date after today:
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/src/cli/programme/drive/pass.rs`,
  `crates/relais/src/cli/programme/drive/main_red.rs`,
  `crates/relais/src/cli/programme/drive/eligible.rs`.
  `read_stranded`'s released branch skips a ticket due later; `read_frontier`
  uses the same `today` and names the date in its dry-run lines:
  `crates/relais/src/cli/programme/drive/read.rs`.
  Release wording: `crates/relais/src/cli/programme/rearm.rs`,
  `crates/relais/src/cli/mod.rs`, `claude-plugin/skills/programme/SKILL.md`.
  Tests: `later` over yesterday, today, tomorrow and no date; one binary test in
  `crates/relais/tests/programme_drive.rs` that sets `due` in the ticket file.
  Rule text: `features/work-programme-tickets.md`; release note:
  `changes/released-ticket-due-date.md`.

## Verification
- Binary drive test, released and parked ticket, `due` 2999-01-01 → no launch,
  release still in `events.json`; `drive --dry-run` prints `released t1: waits
  until due 2999-01-01` and no `not startable`. Same ticket, `due` today → one
  launch, release cleared → **passed**.
- The same test with the filling in `pass.rs` removed → **failed** at the launch
  count (2, expected 1). With the skip in `read.rs` removed → **failed** at the
  same assertion (2, expected 1).
- The drive unit tests and binary tests that name due, release, rearm, stranded
  or parked → **passed** (18 and 9). An earlier run at load 45 failed
  `a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun` at line 1311,
  the flake of ticket `nomad-lava-the-rearm-rerun-drive-test-is-flaky-under-load`;
  it passed on the final code.

## Implementation review
- implementation-review (opus): approve-with-changes; name and test order fixed, plan
  records here. Delta: approve-with-changes, both left were this commit (107k + 28k).
- backend (sonnet): approve, no finding (80k, 50 s).
- lang:rust (sonnet): approve-with-changes; `is_later` and test-only `Default` fixed.
  Delta: approve (59k + 17k).

## Decision log
- 2026-12-24 — the fleet decisions pack refresh (`.adr/packs/decisions.pack`,
  `.adr/records/HEADS.md`) rides this branch as its own commit, because the
  worktree start step found the pack behind and refreshes travel with a task.
- 2026-12-24 — the carried review finding is done: the result line for a
  judgement run still under way also says "once it is due".

## Outcome
Shipped as planned: a released ticket parked on its branch waits for its date.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=6df20fa74346 -->
