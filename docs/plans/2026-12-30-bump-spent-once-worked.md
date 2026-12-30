---
status: done
branch: prog/follow-ups/trusty-drum-a-bump-is-spent-only-once-its-session-has-worked
repos: [relais]
adrs: [ADR-0028]
ticket: relais:follow-ups/trusty-drum-a-bump-is-spent-only-once-its-session-has-worked
plan-id: p-01MB3ATD21TF689NRYRF0HAEA4
---
# Bump spent once worked

## Review panel

👉 **Decide:** none — approve if 2 automatic restarts before judgement is enough.
**Changed by review:** sidecar for idle sessions; salvage and cut-off rules kept; same-second guard.
📍 relais · 1 phase · 1 release · 741 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve-with-changes; 7 carried; words 648 → 741 (×1.14).


## Picture

```
 bump t -> queue -> launch (entry stays, ticket_bump_launched)
                      |
      t's newest launch, as a later pass reads it
                      |
   running -----------+--> keep
   DONE/HELD report --+--> spend  (ticket_bump_spent)
   alive >= 5 min ----+--> spend
   else --------------+--> keep   (ticket_bump_kept)
                             1st, 2nd: ready again, no event
                             3rd: judged as any ended launch
```

The entry now leaves the queue when the launch is read back, not when it starts.

## Goal

A bump is an order that a ticket goes first. A launch that did no work no
longer uses it up: the entry stays in the queue and the next pass starts the
ticket again. On 2026-12-26 a bumped ticket's launch died at once on
`ENOTFOUND` and the bump was gone.

## Non-goals

- Reading commits or relais runs as proof of work: a ticket session takes far
  more than 5 minutes to reach either.
- A cluster launch that started an actor: its end is not dated on this host,
  so it spends the bump as today.
- The network gate and the restart of cut-off launches, unchanged.

## Code review

- relais: backend, lang:rust, unix (tui left out: no screen change)

## Behaviour

A queued bump covers a launch made at or after the bump
(`launched_at * 1000 >= at_ms`: a launch in the bump's own second is
ambiguous and neither spends it nor is restarted by it). A bump given while the ticket already runs is
not spent by that session. The spending runs in `read_launches` before the
`covered || interrupted` `continue`, so a released launch still spends.

1. At launch the entry stays. `ticket_bump_launched` is journalled as today.
2. A later pass reads the ticket's newest launch:
   - running: nothing; the entry stays even when the ticket already reads
     closed;
   - `DONE` or `HELD` report: the entry is removed and `ticket_bump_spent`
     journalled (`session`, `why`: `report`). Spending removes only the entry with
     the `at_ms` it judged, never a later bump of the ticket (`unbump` still
     removes them all);
   - no report, but an exit status that parses, in a file dated 300 s or more
     after the launch: spent the same way (`why`: `lived`). An empty or missing
     exit file is not dated;
   - a cluster launch: kept if no actor started, else spent (`why`: `cluster`);
   - otherwise the launch is idle and the entry stays.
3. An idle launch follows the existing rules, unchanged, when the network cut
   it off, when its ticket has an unmerged `prog/` branch (ADR-0026 restarts
   it), or when it is released, kept back by the map (judged at once) or
   already has an event.
4. Any other idle launch of an open ticket is recorded in a sidecar,
   `programme-bumps/idle/`, written by rename and removed with the entry; the
   entry file is never rewritten, so an `unbump` cannot be undone.
   `ticket_bump_kept` and one line in `pass.log` are written once per session.
   With 1 or 2 recorded sessions, and only once written, the ticket is ready
   again (unless due later), ranked by its bump: no event, no counted hold.
5. At the 3rd the launch is judged as any ended launch, and the line says so.
6. A dry run writes nothing. A running bumped ticket records no `disk_low`
   wait.
7. `relais programme bumps` shows an in-flight ticket as `in-flight`; `held` is
   left for a handoff hold or review. `relais programme bump` on an in-flight
   ticket says the bump stays queued, not that a hand launch must free it.

## Phases

- [x] Phase 1 — spend, keep and restart; output words and release note:
  `crates/greenlift-programme/src/programme/bumps.rs`,
  `crates/greenlift/src/cli/programme/drive/bump_spend.rs` (new),
  `crates/greenlift/src/cli/programme/drive.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/drive/bump_waits.rs`,
  `crates/greenlift/src/cli/programme/drive/bump_waits/tests.rs`,
  `crates/greenlift/src/cli/programme/bump.rs`,
  `crates/greenlift/src/cli/mod.rs`, `changes/bump-spent-once-worked.md`

## Decision log

- 2026-12-30 — decided-by: agent (ADR-0080): work is a report or 300 s alive,
  because both are read from the launch row and its exit file; a commit or a
  run needs a second reader and comes later than 300 s.
- 2026-12-30 — decided-by: agent (ADR-0080): 2 restarts, then judgement,
  because a session that dies every time (refused auth) must not relaunch
  every minute.
- 2026-12-30 — implementation review: ADR-0028 replaces ADR-0026 for the
  bumped idle launch; a ticket the map keeps back is judged at once, not
  restarted.

## Verification

- Built binary, scratch repo and state, `bump alpha:p/t2`, then
  `programme drive p` with a fake `claude` that exits 1 at once. Expected: t2
  first, two restarts, then judgement, the bump kept. Observed: passes 2 and 3
  launched t2 again (`bump kept t2 … 1 of 2`, `2 of 2`), pass 4 launched none
  and ran `event ended t2`; `bumps` still listed t2; 3 `ticket_bump_kept`.
- Same, the fake `claude` reporting `HELD person: a key`. Expected: spent.
  Observed: `ticket_bump_spent` `why: report`, `no bumps queued`.
- `bumps` while the launch ran: `in-flight`. `bumps --help` names it and says
  when an entry leaves.
- `cargo test -p greenlift-programme -p greenlift bump`: the cases above plus
  1 h alive, empty exit file, same-second, dry run, branch, released, cut off,
  kept back, not due, cluster, running closed ticket, two entry files.
  Observed: 36 + 8 + 1 + 13 passed, 0 failed.

## Implementation review

- implementation-review: approve-with-changes after rework (ADR-0028, verification, flag) and two deltas; opus, ~318k, 218 s.
- backend: approve-with-changes; merged-head test fixed, the wrong `restarting` skip removed; sonnet, ~204k, 231 s.
- lang:rust: approve; typed spend errors, one `create_private`, no flag; sonnet, ~114k, 74 s.
- unix: approve; `held` change noted in the release note, dry-run order matches; sonnet, ~102k, 69 s.
- deliberate: left to the drive's fold to file (the session's `leftovers:`): a stale-merged-head test and comment, the restart log wording, a feature line.

A merged branch whose parked head makes an event (stale, or judged by the
stranded pass) is judged, although the pass already said it starts again.

## Full reviews (reference)

Round 1 (sonnet): backend, lang:rust, tui, unix, all approve-with-changes
(cut-off and not-due launches, sidecar instead of an entry rewrite, closed
ticket kept while running, ADR-0026 salvage, spend placement, `in-flight`,
`pass.log` lines, empty exit file). Rejected: a `--json` idle count.

Round 2, carried into implementation:
- backend: tests for cut-off, unmerged branch, not-due, cluster and disk
  floor; the picture omits rule 3's exceptions.
- lang:rust: the sidecar names its `at_ms`; a dry run counts the would-be
  record as written; a test per claim (`HELD`, cluster, `ticket_bump_kept`
  once over two passes, the `bump` warning).
- tui: the `bumps` help and release note name `in-flight`.

Codex: approve-with-changes, 2 high, both applied.

Final backend delta, carried into implementation: the sidecar is one per entry
file and only that entry and sidecar are spent; items 2 to 5 apply only to a
covered launch; a bump of an already queued ticket keeps the older entry;
tests for a same-second launch and for spending one of two entry files.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=629d038d3e2f -->
