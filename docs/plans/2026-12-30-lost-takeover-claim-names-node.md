---
status: done
branch: prog/fleet-orchestrator/shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node
plan-id: p-01MB3TQMGPK947TSF6X8EDCGD1
---
# A timed-out takeover claim still names the node

## Review panel

👉 **Decide:** none — approve if reading the row back after a lost claim is enough.
**Changed by review:** epoch check; half-done takeover line; docs.
📍 relais · 1 phase · 699 words · next: Phase 1. Panel: backend (sonnet-5-6); earlier: tui, unix, lang:rust, codex.
**Verdicts:** 1 approve-with-changes; 5 carried; words 440 → 699 (×1.59).

## Picture

```
claim hits its wall -> read the row back
  our one new grant, no S -> "taken over from N (S)"
  our one new grant, S    -> "was not taken over: the row still names N (S)"
  anything else           -> silent
  not read                -> "may have been taken over from N (S)"
```

The drive names the previous holder, or says what it could not confirm.

## Goal

When a drive's `programme claim` reaches its wall after the primary granted a
takeover, the drive still says which node and session the ticket was taken
from. Today only the claim process prints that line: it is lost when the process is
killed before printing, and otherwise survives only in the tail of the timeout
error, which may cut it.

## Non-goals

- The claim's wall, its release and the next pass's retry stay as they are.
- A claim killed between the grant and the row's clear leaves the row naming
  the old session with no hold, which bars the ticket on every other node. It
  predates this change and is reported as a leftover, not fixed here.

## Code review

- relais: backend, lang:rust, unix (tui left out: one stderr line, no screen)

## Behaviour

On a claim that reached its wall, and only for a ticket whose row, as this
pass read it, was open to a takeover from another node (`lapsed_elsewhere`),
the drive reads the ticket's row back from the primary, inside `claim`, before
the pass releases it:

Ours means: the read-back hold's holder is `holder_of(pass_session)` (which
covers a task scope; `hold_is` reads only the pass's cached rows), and the
row's `epoch` is exactly one above the pass's read. An epoch goes up once per
grant, so this claim's grant was the only one since the pass read the row.

| the row read back | the drive says |
|---|---|
| ours, live or lapsed, the record naming no session | `greenlift: <slug> <id> taken over from <node> (<session>): its lease lapsed` (`hold::taken_over_line`) |
| ours, the record still naming `<session>` (killed before the clear) | `greenlift: <slug> <id> was not taken over: the row still names <node> (<session>)` |
| anything else | nothing: no grant to this claim took the lapsed lease over (one still in flight is missed) |
| not read | `greenlift: <slug> <id> may have been taken over from <node> (<session>): the claim did not answer and the primary was not read`, then `next: check the primary, then greenlift programme holders` (the end-of-command outage notice may repeat this line; accepted, since a tick with an outage already recorded prints no notice) |

The claim's error is returned as before. A local shared state has no rows, so
nothing changes there. A read back that fails counts as any failed shared read
(`Fleet::call`): the primary is unread for the rest of the command, which says
so and records `primary_unread`.

## Phases

- [x] Phase 1 — read the row back on a timed-out claim, with tests:
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`,
  `changes/lost-takeover-claim-names-node.md`, the new lines in the table of
  `docs/cli.md` and under Takeover in `docs/shared-state.md`; then the ticket file
  `docs/programmes/fleet-orchestrator/shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node.md`
  is closed with its Resolution.

## Decision log

- 2026-12-30 — the drive reads the row it already holds and reads it back,
  rather than the claim writing the previous holder somewhere: no new state,
  and the pass already knows the node and session.
- 2026-12-31 — after review round 1 the change also touches
  `crates/greenlift/src/shared_state/conformance/fleet_rows.rs` (a grant adds one
  epoch) and `features/share-state-between-nodes.md`, and `was not taken over`
  carries `next: on <node>, greenlift programme drive <slug>`, since the row keeps
  the ticket on that node.
- 2026-12-31 — rebased on main; one conflict, two functions added at one place in
  `drive/fleet.rs`, both kept.

## Verification

- Phase 1: six tests in `drive/fleet/tests.rs` drive a real claim core
  against the fake primary and answer the drive with a `TimedOut` error,
  through a helper that returns the walk's failures (`Node::tick` asserts there
  are none), so each also asserts the claim's error is still returned: claim
  granted then lost → one `taken over from` line; claim never made → no line; a peer's grant and release between the pass's
  read and the claim → no line; a peer's live takeover → no line;
  grant made but the row not cleared → `was not taken over`; primary unread on
  the read back → the `may have been` and `next:` lines and `is_down()`. The
  first fails without the change → 55 `fleet::tests` pass, the six lost-claim
  tests among them. With the call to `say_lost_takeover` removed, three fail,
  the first included.
- Holder check: with it removed, `a_peers_live_takeover_is_not_said_as_this_nodes`
  fails, alone.
- Limit: no real claim process was killed at its wall, and no claim was timed out
  against the deployed primary; the tests answer `TimedOut` from a stub over the
  in-memory primary, and the epoch case ran against that one only.
- Conformance: `shared_state` lib tests, 62 pass, `the_fake_passes_every_fleet_rows_check`
  (which runs the epoch case) among them.

## Implementation review

Round 1, tree 3140f4ecc8fc: unix approve; implementation, backend and lang:rust
approve-with-changes, every finding fixed on 2026-12-31.
Round 1, rebased tree 1d371ef3697b: lang:rust and unix approve (59k, 23 s; 53k, 20 s).
implementation approve-with-changes, 3 low, fixed (112k, 67 s); backend
approve-with-changes, 1 low, fixed (93k, 114 s).
Delta, tree e1a46167eaeb: implementation approve (43k, 32 s), 1 low kept, deliberate: wording
of the `holds-until:` note, after the Delta; backend approve (14k, 9 s).
Rebased tree 16b48c0c1851: unix approve (46k, 10 s); lang:rust approve-with-changes (44k, 18 s),
1 low kept, deliberate: wording; the epoch sentence covers the second-grant case.

## Full reviews (reference)

- Round 1, backend: approve-with-changes, 2 high, 2 medium, all applied (77k, 41 s).
- Round 1, lang:rust: approve-with-changes, 2 medium, 2 low, all applied (62k, 76 s).
- Round 1, tui: approve-with-changes, 1 medium, 1 low, all applied (30k, 29 s).
- Round 1, unix: approve-with-changes, 1 medium, 2 low, all applied (43k, 41 s).
- Round 2, backend: approve (39k, 25 s). tui: approve (12k, 5 s).
- Round 2, lang:rust: approve-with-changes, 1 low, carried: compare the read-back
  row's holder with `holder_of(pass_session)`; `hold_is` reads cached rows.
- Round 2, unix: approve, 1 low, carried: a hand drive prints the `next:` line
  twice on the unread path; accepted.

- Codex: approve-with-changes, 1 high (a peer takes over between the read and
  the claim), applied: "ours" needs our hold at the read's epoch plus one.
- Backend deltas after it: approve-with-changes twice; last 3 carried: the peer
  test also clears the session; a conformance case for the +1 epoch; the named
  node resuming, clearing and releasing still reads as taken over (accepted).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=e2ddc18046ef -->
