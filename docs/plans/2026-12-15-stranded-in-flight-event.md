---
status: done
branch: prog/fleet-orchestrator/t46-stranded-in-flight-becomes-event
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t46-stranded-in-flight-becomes-event
plan-id: p-01M9VKZ1B4D4XEQ3Z0DE3A06FC
---
# A stranded in-flight ticket becomes an event

## Review panel

👉 **Decide:** none — approve if one `ended` event per stranded branch head, reusing the existing run path, is enough.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** failure and rollback notes, a summary log line, observable Verification checks.
**Verdicts:** 2 approve, 2 approve-with-changes (lows carried); 5 carried; words 504 → 651 (×1.29, review fixes); remove 0, merge 0.
📄 Full reviews: none saved (agent-decided in a drive).

## Picture

```
drive pass
  read launches -> Ended/Held/Done events (as today)
  read stranded -> per open ticket with a prog/ branch:
     claim, running launch, launch event,
     budget relaunch, closed, held: -> none
     newest commit or launch <= 24 h     -> none
     else one `ended` event, keyed by
       stranded:<id>:<branch head sha>
  read frontier -> the ticket is the event's
```

The picture shows one pass: the new step sits between the launches and the
frontier, and keeps the ticket out of the frontier.

## Goal

The frontier skips an open ticket that has a `prog/` branch and the drive
only makes events from its launch records, so a ticket whose branch outlived
its session is seen by nothing. After this change each pass turns such a
ticket into one `ended` event per branch head, so the larger model reads the
branch and PR and relaunches, closes or holds it.

## Non-goals

- No change to the frontier's in-flight rule or `programme show`.
- No new event kind: the event is `ended`, so its model, caps, retries and
  `ticket_held` paging are unchanged. How a `HELD` answer to it returns
  follows ticket t45 and is not built here.
- No scan of other programmes' maps.

## Code review

- relais: backend, lang:rust, unix (tui left out: no screen, no output change)

## Behaviour

- `load::ref_heads` lists every `prog/<slug>/<id>` ref with its tip, commit
  time and `merged` (the existing `branch_is_merged`); `branch_tips` is
  now a filter over it, behaviour unchanged. `Programme::branch_heads`
  returns the newest head per ticket (an unmerged ref beats a merged one).
- `drive::stranded_event(head, launched_at, now)`: an event when the newer of
  the branch commit and the ticket's newest launch start is over 24 h old.
  Key `stranded:<id>:<tip>`, kind `ended`, detail `merged` or `idle <n>h`.
  The brief for a merged head reads "close the ticket or say why not".
- `Pass::read_stranded` runs after `read_launches`. Skipped: a ticket with a
  running or unrecorded launch (a live claim shows as one), one whose launch
  event is made or pending (`evented`, which also covers a given-up event),
  a budget relaunch, a closed ticket, a `held:` Handoff (f106). Every head
  key is inserted in `listed`, so its store entry outlives the 7-day prune
  and one head never makes a second event. The ticket joins `evented`, so
  the frontier does not relaunch it.

A merged head uses the same 24 h gate. `merged` runs `merge-tree
--write-tree`, which can write loose tree objects; a git failure there reads
as not merged, so the head gets `idle <n>h` and never the close brief. A
failed ref listing logs one line to stderr and makes no event; the pass
goes on. A head whose entry is already complete on an unchanged tip pages
once through the existing `ticket_held` of `settle` (the ticket stays
out of the frontier), never silently. A new head sha keys a new event; a
revert is the rollback, as only store entries are written. The pass logs
`stranded: N ticket(s) -> events` when N > 0 (existing log channel, plain
text), and the first live scan's count is recorded in the Resolution; above
5 events, a per-pass cap is filed as a follow-up.

## Verification

- Observable: a merged branch, open ticket, commit over 24 h old gives one
  `ended` event, detail `merged`, key `stranded:<id>:<tip>`; the same head
  in a second pass, or after the 7-day prune, gives none; an idle branch
  gives `idle <n>h`; a head under 24 h, a closed ticket and a `held:`
  ticket give none; a head complete on its tip leaves the ticket out of
  the frontier.
- Unit tests for each of these, and for the summary line.
- `cargo test -p relais` for the programme and drive tests, `cargo clippy`.

## Phases

- [x] Phase 1 — `crates/relais/src/programme/load.rs`, `crates/relais/src/programme/drive.rs`, `crates/relais/src/cli/programme/drive.rs`: the head listing, the rule and brief, the pass step, tests.

## Outcome

Verified: `cargo test -p relais` 1585 + 197 passed, then the programme tests again after the review fixes (350 lib, all green), clippy clean; a dry run of the built binary on the relais follow-ups map printed `stranded: 1 ticket(s) -> events`.

## Implementation review

- implementation-review (opus): approve after one delta; fixed the output parameter, untested filters, a masked 24 h case and a misplaced doc comment.
- code-review backend (sonnet): approve-with-changes; fixed pruning of stranded keys on a failed listing and missing tests; the branch is read twice per pass (`holds-until`).
- code-review lang:rust (sonnet): approve; `Stranded` brief selection stays a detail constant, `deliberate:` a new `EventKind` would change `events.json` and every match.
- code-review unix (sonnet): approve; no findings to fix.
- Feature drift: a Rule line was added to `features/work-programme-tickets.md`.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=30d7a432e2ce -->
