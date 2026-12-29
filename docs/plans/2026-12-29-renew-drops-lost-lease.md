---
status: done
branch: prog/fleet-orchestrator/flat-candle-renew-answering-lost-drops-the-lease-it-resumed
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/flat-candle-renew-answering-lost-drops-the-lease-it-resumed
plan-id: p-01MB0EEVP6CQC11TG0A4M6F599
---
# Renew drops lost lease

## Review panel

👉 **Decide:** none — approve if giving the lease back before `Lost` is the whole fix.
**Changed by review:** tests claim through the raw state; a failed give-back is tested; the `held by` limit is stated.
📍 relais · 1 phase · 530 words · next: Phase 1: tests, then the give-back. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** 4 approve; codex approve; 0 carried; words 432 → 530 (×1.23).
📄 Full reviews: [reviews](2026-12-29-renew-drops-lost-lease.reviews.md)

## Picture

```
 renew(mac, "mac-t1"), the row names homelab's session "homelab-t1"

 hold on the row        today                       after
 mac-t1, live/lapsed    Lost, hold kept             give back -> Lost
 homelab-t1, lapsed     give back -> Lost           same, now tested
```

Only the first row changes: a resumed lease is given back before `Lost`.

## Goal

When `renew` answers `Lost` because the row names another node's session, this
node no longer keeps the ticket's lease. Today the path that resumed the lease
returns `Lost` and leaves a freshly extended hold in place for 30 minutes, and
every later pass extends it again, so the session that the row names cannot
renew. The path that claims an unheld or lapsed row already gives its lease
back.

## Non-goals

- Taking over a lapsed lease, or stopping the session that lost it: ticket
  `jade-grouse`.
- What the drive prints on `Lost` (`renew_lease` in `fleet.rs`). Known limit:
  `held by <session>` names the session on the row, which may hold no lease, so
  `greenlift programme holders` may then list nothing for the ticket.
- A task-scoped hold: `release_hold` leaves it to the task, as decided.

## Code review
- relais: backend, lang:rust (unix, tui left out: no command, flag or output changes)

## Behaviour

- `renew` for a session whose hold is on a row that names another node's
  session answers `Lost { holder: <that session> }`, and the row then has no
  hold (under a task scope the hold stays with the task). This is the same whether the hold was live or had lapsed. The row's
  record is unchanged.
- A give-back that fails is printed by `give_back_lease`, as on the claim path;
  the answer is still `Lost`. A later `renew` resumes the hold and tries the
  give-back again, printing each failure; the hold ends by itself only once
  those passes stop.
- `renew` on a row whose other node's hold lapsed answers `Lost` naming that
  node's session, keeps no hold, and leaves the record unchanged.
- `Renewed` and `Claimed` are unchanged.

## Features

- `share-state-between-nodes`: the Rule on a row that names another node's
  session covers a resumed hold as well as a just-claimed one.

## Phases

- [x] Phase 1 — tests first, then the give-back before `Lost` on the resumed
  path: `crates/greenlift/tests/fleet_claim.rs`,
  `crates/greenlift/src/shared_state/tick.rs`,
  `features/share-state-between-nodes.md`, `docs/shared-state.md`,
  `changes/renew-drops-lost-lease.md`,
  `docs/programmes/fleet-orchestrator/flat-candle-renew-answering-lost-drops-the-lease-it-resumed.md`

## Decision log

- 2026-12-29 — give back after the resume rather than skip the resume: a live
  hold must be released too, and a release needs the current lease.
- 2026-12-29 — the implementation review added the feature Rule, the paragraph
  in `docs/shared-state.md` and the end of the failed give-back test.

## Verification

- Phase 1, resumed path: on a `FakeState`, `homelab` launches `t1` and gives its
  hold back, `mac-t1` claims it through `SharedState::claim_ticket` itself (not
  `Node::claim`, which gives the grant back on another node's row), the row
  shows `mac-t1`'s hold, `renew` for `mac-t1` → `Lost` naming
  `homelab-t1`, no hold, record unchanged; the same after the hold lapsed →
  observed for both; `renew` for `homelab-t1` then answers `Claimed`
- Phase 1, the test before the fix → it fails on the kept hold → observed:
  `resumed-live: Some(RowHold { holder: … "mac-t1" …})`, 15 others pass
- Phase 1, failed give-back: the resumed-path setup, then
  `set_releases_fail(Some(..))`, `renew` for `mac-t1` → `Ok(Lost)` naming
  `homelab-t1`, hold still there, record unchanged → observed, on two
  renewals in a row; once releases work, the next renewal drops the hold
- Phase 1, lapsed peer: `homelab` launches `t1`, 31 minutes pass, `renew` for
  `mac-t1` → `Lost` naming `homelab-t1`, no hold, record unchanged → observed; without
  the claim path's give-back the test fails
- Command: `cargo test -p greenlift --test fleet_claim` → all pass → observed
  with `--features conformance`: 16 passed

## Outcome

`renew` gives the resumed lease back before `Lost`, with the feature Rule and
the shared-state doc saying so. Seen on a `FakeState` only.

## Implementation review

- implementation-review (opus): approve-with-changes, Delta approve-with-changes; feature Rule fixed, plan status closed here; 132k tokens, 58 s.
- code-review-backend (sonnet): approve-with-changes, Delta approve; feature Rule and the test's end fixed; 94k tokens, 42 s.
- code-review-language, rust (sonnet): approve, Delta approve; 63k tokens, 45 s. deliberate: no shared `Lost` helper, two short copies.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=148202cbd419 -->
