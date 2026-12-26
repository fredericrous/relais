---
status: done
branch: prog/follow-ups/jaunty-orbit-a-bumped-ticket-lost-a-freed-host-place-to-anoth
repos: [relais]
adrs: []
ticket: relais:follow-ups/jaunty-orbit-a-bumped-ticket-lost-a-freed-host-place-to-anoth
plan-id: p-01MAR0394802NWVWF8PZ8NCSVG
---
# A bumped ticket says why it waits

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase · done. Panel: backend, lang:rust, tui, unix (sonnet), codex (0.169.0).
**Changed by review:** every exit of a pass is judged; the six-hour streak follows the budget read, not the reason; an unwritable directory journals nothing.
**Verdicts:** 4 approve-with-changes, then 1 approve and 3 with changes; codex with changes; 7 carried; words 1084 → 1548 (×1.43, findings only); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-26-bumped-ticket-says-why-it-waits.reviews.md)

## Picture

```
one free place; bump B of relais (disk budget 0); F: factory, homelab

now     walk: B refused, in silence > F starts      bumps: B ready
after   walk: B refused             > F starts      bumps: B ready
              |                                       waits: <why>
              +> pass.log, every pass     bump waits B: <why>
              +> events.jsonl, once       ticket_bump_waiting
              +> page, once after 6 h     BUMP WAITS B

<why> = worktree budget (relais allows 0)
```

The start order does not change; the refusal gets a voice.

## Goal

A bumped ticket that is ready and does not start always has a recorded reason:
in `events.jsonl`, in its map's `pass.log`, and in `relais programme bumps`. The
person decided this on 2026-12-25 (the ticket's reading 2): the freed place
still goes to the next ticket whose repository can use it.

## Non-goals

- Holding the place for the bump, or any change to ADR-0021's order.
- `ticket_bump_failed` repeated at each pass for a lasting failure: f253.
- A hand drive that ignores the bump order: f252.
- Cleaning disk space: `relais programme reap` stays the remedy.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

1. **The reason.** It is an enum whose serde name is its word: `MapLine`'s `over`
   and `mac_over` and the argument of `wait_for` carry it, and the pass keeps the
   `Start` outcome of each bumped ticket, so none is read back from a message.
   One function in `drive/bump_waits.rs` judges each bump of the map that is
   still queued. `Pass::finish` calls it before its event runs, so every walk
   and every map left out of it is judged; the disk-floor leave calls it too.
   A bump that is ready and did not start gets the first reason that applies:
   - its own claim, clone or launch did not start it (`start_failed`), or its
     map stopped starting after a sibling's launch failed (`map_failed`);
   - the walk was cut: `stopped` or `interrupted`;
   - `worktree_budget`: `worktree budget (<repo> allows <n>)`, where `<repo>` is the
     ticket's repository (the person's example: `relais allows 0`). It is named even
     when the host is full too, since a free place would not start the ticket;
   - `load_high` or `host_full`, in the words `drive` already prints;
   - `capacity_unread`: the map's capacity ask failed;
   - the map starts nothing: another drive holds the starts lock
     (`starts_busy`), a drift verdict (`drift`), more tickets than the charter
     allows (`scope`), event runs that go first (`event_runs`);
   - else `other`, in the words of the map's summary.

   `worktree_budget` applies only to a ticket whose place of start is the Mac.
   The pass keeps what it observed of the budget (unread, room, or refused with
   `<n>` left) apart from the reason. `<n>` is what admission would find now: the
   budget read again, less this map's own starts, never the first snapshot.

   A bump that main-red holds back gets `main_red`, one whose ended session
   waits for its judgement run gets `event_runs`, and under the disk floor every
   queued bump gets `disk_low` (read with `Bumps::for_map`, never
   `queued_bumps`: the pass has not read the open tickets there, and it would
   drop every entry as closed). A blocked, held, running or not-yet-due bump
   gets no reason here: `bumps` already shows its state.
2. **Where it is kept.** `<state>/programme-bumps/waits/<encoded ticket>.json`,
   one file per bump, written atomically at each pass: ticket, the bump's arrival,
   the reason's word and text, when it was judged, which reasons were
   journalled, since when the current reason has held, since when the budget has refused it, and whether
   its page was sent. A pass that finds the bump blocked, held, running or not due
   ends the streak. The bump's removal (launched, unbumped or closed) removes it,
   and a file whose arrival is not the queued bump's is ignored. An older relais
   skips the directory: it is no `.json` entry.
3. **`events.jsonl`**: `ticket_bump_waiting` with `ticket`, `repo`, `reason` and
   `detail`, once per bump and reason, so a wait that goes back and forth between
   two reasons writes two lines and not one a minute. `disk_low` writes none: the
   pass has not read which bumps are ready, and the tick already pages that
   episode.
4. **`pass.log`**: `bump waits <id>: <text>` at each pass, beside the capacity
   line. A dry run prints the line and writes nothing.
5. **The page.** A bump that has been refused by `worktree_budget`, with no break as defined below, for
   6 hours or more appends `ticket_bump_stuck`, once per bump. Only a pass that
   read the budget and found room for the ticket, or that finds it blocked,
   held, running or not due, is a break. The observation
   decides, not the reason's word: a launch that failed after the budget
   admitted it is a break, and a pass that did not read the budget neither
   breaks the streak nor pages. The page's identity is
   the ticket and the bump's arrival.
   The notifier pages:
   `BUMP WAITS <ticket> - 7h, worktree budget (relais allows 0)`, then
   `Free places go to other repositories until disk space is back.`, then
   `List what can be freed; run it without --dry-run to free it:`, then
   `relais programme reap --all --dry-run`. Six hours is what
   `main_red_stuck` uses.
6. **`relais programme bumps`**: under a `ready` row, one more line,
   `  waits: <text>`, cut to 80 columns. Every reason's text is at most 71
   characters, so it is not cut for usual names, and is short enough to keep a
   command whole: `disk_low` reads `disk low; relais programme reap --all --dry-run`,
   and `stopped` reads `orchestrator stopped; relais orchestrator start`.
   JSON rows gain `waits`: `null`, or
   `{"reason", "detail", "since_ms", "judged_ms"}`. When no judgement of the last
   10 minutes exists, the line says why none can: `orchestrator stopped`, the
   map's pause, `due <date>`, or `no drive pass has judged it for 2h` (`yet` when
   none ever did). In JSON these are `stopped`, `paused`, `due_later` and
   `unjudged`, with `null` times. The first three are read live, so they win over
   a recorded reason. The `bumps` help in `cli/mod.rs` documents the `waits:`
   line and the JSON `waits` field, and tells scripts to use `--json`.
7. A state file that cannot be written or read is a warning, never a failed
   pass. The temporary file is written first, then the event is appended, then the
   file is renamed: a crash repeats one line and loses none, and a directory that
   cannot be written appends none.

## Phases

- [x] Phase 1 — the store of waits, the pass's judgement, the `bumps` line, the
  page, the tests and the documents:
  `crates/greenlift-programme/src/programme/bumps.rs`,
  `crates/greenlift-programme/src/programme/bumps/waits.rs`,
  `crates/greenlift-programme/src/programme/notify.rs`,
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/src/cli/programme/drive/bump_waits.rs`,
  `crates/relais/src/cli/programme/drive/queue.rs`,
  `crates/relais/src/cli/programme/drive/start.rs`,
  `crates/relais/src/cli/programme/drive/steps.rs`,
  `crates/relais/src/cli/programme/bump.rs`,
  `crates/relais/src/cli/mod.rs`,
  `crates/relais/tests/programme_bump.rs`,
  `features/work-programme-tickets.md`,
  `claude-plugin/skills/programme/SKILL.md`,
  `changes/bumped-ticket-says-why-it-waits.md`,
  `docs/programmes/follow-ups/jaunty-orbit-a-bumped-ticket-lost-a-freed-host-place-to-anoth.md`

## Features

- `work-programme-tickets`: a new Rule, what a ready bumped ticket that does not
  start says.

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| walk: one place, a bumped ticket of a repository whose budget is 0, a factory ticket of another repository | the factory ticket starts; one `ticket_bump_waiting` with `worktree_budget`; `bump waits` in its map's `pass.log`; the wait file says `relais allows 0` | as expected: `a_refused_bump_says_its_worktree_budget_while_the_factory_ticket_starts` |
| the same walk three times, then host full, then budget again | two journal lines, one per reason | as expected: `each_reason_is_journalled_once` |
| the budget lifts and the ticket starts | `ticket_bump_launched`, and no wait file | as expected: `a_lifted_budget_starts_the_ticket_and_drops_its_wait` |
| first refused 6 h ago, an `event_runs` pass and a `starts_busy` pass since, still on the budget, two passes | one `ticket_bump_stuck`; its page names the ticket, the wait and `reap` | as expected: `six_hours_on_the_budget_page_once_through_passes_that_start_nothing` |
| waits on a full host for 6 h; or on the budget, then blocked for 7 h, then on the budget again | no `ticket_bump_stuck` | as expected: `a_full_host_or_an_interrupted_streak_pages_nothing` |
| disk under its floor, two open bumps | both stay queued, each recorded `disk_low`; no event | as expected: `a_full_disk_records_every_queued_bump_and_no_event` |
| two maps of one repository with room for one: the first's launch takes it, then the second's bump is judged | `worktree_budget`, `allows 0`; another repository still starts | as expected: `a_sibling_map_that_takes_the_last_worktree_leaves_the_bump_none` |
| 5 h refused, then admitted but its launch failed, then refused for 2 h | no `ticket_bump_stuck` | as expected: `a_failed_launch_breaks_the_streak` |
| each other reason of Behaviour 1 | its word is recorded; a blocked, running or later-due bump records none | as expected: `every_other_reason_is_recorded_by_its_word`, `a_blocked_running_later_or_release_bound_bump_records_nothing` |
| dry run | the line is printed; the state directory is unchanged | as expected: `a_dry_run_prints_the_line_and_writes_nothing` |
| an entry unbumped, then bumped again | the new bump's reasons are journalled afresh | as expected: `a_bump_made_again_is_journalled_afresh` |
| `relais programme bumps`, the real binary on a scratch state: recorded, stale, none, stopped, paused, later due | the `waits:` line of each, 80 columns at most, and its JSON | as expected, with the binary: `bumps_says_why_a_ready_ticket_waits`, `bumps_says_what_stops_the_passes_now_over_a_recorded_wait` |
| the wait file does not parse, or its directory is read-only | a warning; the pass and `bumps` still succeed; three passes on a read-only directory append no bump event | as expected: `an_unreadable_wait_is_a_warning_and_no_failure`, `a_read_only_wait_directory_warns_and_appends_no_event`, `bumps_shows_no_wait_under_a_blocked_row_and_warns_on_a_garbled_one` |

## Rollback

Revert the commit. The `waits/` directory is then ignored.

## Decision log

- 2026-12-25: skip the bump and say why, not hold the place: the person.
- 2026-12-26: `decided-by: agent (ADR-0080)`: the page comes after 6 hours of
  waiting on the budget, not of being queued: a bump can wait on a blocker for
  days before its disk matters.
- 2026-12-26: once per bump and reason, not per episode: a budget near its
  limit changes at each pass.
- 2026-12-26: main renamed relais to greenlift while this was built: the
  `crates/relais` paths of Phase 1 are `crates/greenlift` here. It also touches
  `drive/cause.rs` (the import cycle), `drive/prepare.rs` and `bump/waits.rs`.
- 2026-12-26: a pause reads `paused until <date>: <reason>`, so the 80-column cut
  keeps the date. A fresh judgement with no reason, a lifted stop and an
  unreadable wait file have their own words, all `unjudged` in JSON.
- 2026-12-26: a gap of over 1 hour between two judgements also ends the streak
  (carried finding 4 of the panel): nobody saw the budget refuse in between.
- 2026-12-26: main gained `waits_on` (docile-stork) before the landing: a bump with
  an unmet one is `waiting` in `bumps`, so it gets no reason here, as a blocked one.
- 2026-12-26: the full suite ran to its end on the rebased branch: 3668 passed, 6
  failed, none in this change's code. Five need SIGINT, which the detached run
  inherited ignored, and pass in the foreground; the sixth,
  `a_bounded_run_ends_an_orphaned_git_and_names_no_leftover`, passed 9 reruns alone.
  After the last rebase, in the foreground: the binary's 565 tests, `programme_bump`,
  `programme_drive` and greenlift-programme's library, no failure.

## Implementation review

Round 1 (opus; profiles sonnet): 5 approve-with-changes; 2 blocking, 1 high; fixed. Tokens 154k, 117k, 92k, 73k, 86k; 39 to 92 s.
Delta: backend, unix, tui approve; implementation-review and lang:rust with changes; the blocking one (a test helper) fixed.
Confirming delta: lang:rust approve; implementation-review approve-with-changes, no blocker (42k, 43 s).
Deliberate: flat `reason` and `detail` (one writer); budget wording (the ticket's own); `NOT_STARTED` compared by constant.
After the rebase (main moved `AGENTS.md`): one more delta per seat, with that seat's last low finding, the feature file's order, fixed.
Before landing (rebase, Resolution): four profiles approve; implementation-review with changes, fixed; confirming delta: suite result (this commit), nice-fiddle's test list (deliberate: that ticket's, left to the fold).
After main's `waits_on`: four profiles approve; implementation-review with changes (74k, 64 s), wording and the `bumps` help, fixed.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=70f811698966 -->
