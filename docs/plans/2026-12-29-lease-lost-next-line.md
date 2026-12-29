---
status: done
branch: prog/fleet-orchestrator/cool-pagoda-lease-lost-next-line-depends-on-the-case
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/cool-pagoda-lease-lost-next-line-depends-on-the-case
plan-id: p-01MB0TGZ9MX6JSNYXR1TM8CR4K
---
# Lease lost next line

## Review panel

👉 **Decide:** none — approve if naming the node a tick late after a race is enough.
**Changed by review:** the marker records the node; a stale row names no node; both are tested.
📍 relais · 1 phase · 1 release · next: Phase 1: tests, then the next: line. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** 3 approve, 1 approve-with-changes; codex approve-with-changes; 2 carried; words 388 → 496 (×1.28).📄 Full reviews: [reviews](2026-12-29-lease-lost-next-line.reviews.md)

## Picture

```
 lease lost p t3: the row names <session>; ...

 <session>                       next: today         next: after
 another holder, live hold       programme holders   same
 launched by homelab,            programme holders   on homelab, greenlift
   hold live or none                                 programme drive p
```

Only the second row changes.

## Goal

When a drive pass says `lease lost`, its `next:` line leads somewhere. For a
row that names a session another node launched, `greenlift programme holders`
may list nothing; the line then names that node and its drive, as the
`is on <node>` notice already does.

## Non-goals

- Changing `Renewal`, the `lease lost` line itself, or when it is said, beyond
  saying it once more when its node first becomes known.
- Stopping either session, or taking over a lapsed lease.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour

- `Lost` whose holder is the session another node launched on the ticket's row
  prints `next: on <node>, greenlift programme drive <slug>`, whether or not
  that session holds a live lease.
- Any other `Lost` prints `next: greenlift programme holders`, as today. This
  includes a row that changed between the pass's read and the renewal: the
  holder then does not match the row read, and no node is guessed.
- On a tick the notice is said once per ticket, holder and named node. The
  marker holds the node when one is named, so a notice first said without it
  (row changed after the read) is said once more, with the node line.

## Features

- `share-state-between-nodes`: a new Rule, the lost ticket is said with the node
  its row names.

## Phases

- [x] Phase 1 — in `renew_lease`, find the node with
  `self.fleet_rows.row(id)` and `tick::launched_elsewhere`, kept only when its
  session is the lost holder's id; put that node in the `lease-lost-<id>` marker
  beside the holder's id; one test per case; the docs row and a
  release note: `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`, `docs/cli.md`,
  `docs/shared-state.md`, `features/share-state-between-nodes.md`,
  `changes/lease-lost-next-line.md`,
  `docs/programmes/fleet-orchestrator/cool-pagoda-lease-lost-next-line-depends-on-the-case.md`
  Its tests run with `cargo test -p greenlift --bin greenlift drive::fleet`.

## Verification

- Live hold by another holder, no launch on the row: a tick's pass says
  `lease lost p t3: the row names other; …` then
  `next: greenlift programme holders` (existing test
  `running_sessions_are_renewed_and_a_lost_lease_is_said_once`) → observed.
- Row naming `homelab`'s session `peer`, once with its hold live and once
  released: a pass on `mac` with its own running session `s1` says
  `lease lost p t1: the row names peer; …` then
  `next: on homelab, greenlift programme drive p`; a second tick says nothing.
  The test fails before the fix → observed, both ways, and red on the old code.
- Row changed after the read: the pass reads its rows, then `homelab`'s
  session `peer` takes the ticket; the renewal is lost to `peer` and says
  `next: greenlift programme holders`; the next tick says the notice once with
  `next: on homelab, greenlift programme drive p`, and a third says nothing
  → observed; red on the old code.
- Rows read while naming `peer`, then the ticket taken by another session
  before the renewal: the notice names that session and says
  `next: greenlift programme holders`. It fails without the match on the
  holder's id → observed; red without the match. The same holds for a task whose
  scope equals the id of `peer` (added from Codex's finding).

## Outcome

The `next:` line follows the case. Seen on a `FakeState` only, not against a live
primary.

## Implementation review

- implementation-review (opus): approve-with-changes, Delta the same, no code finding; plan wording and status fixed here; 126k tokens, 64 s.
- code-review-tui (sonnet): approve-with-changes, Delta approve; release note and `docs/cli.md` wording fixed; 73k tokens, 34 s.
- code-review-backend, language (rust), unix (sonnet): approve, no finding; 172k tokens, 90 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=76a5b6d55483 -->
