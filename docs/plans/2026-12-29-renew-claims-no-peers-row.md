---
status: done
branch: prog/fleet-orchestrator/true-donkey-a-losing-node-s-pass-claims-and-gives-back-a-row
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/true-donkey-a-losing-node-s-pass-claims-and-gives-back-a-row
plan-id: p-01MB0QHMJB8M3YK5NTCPNVFX50
---
# Renew claims no peer's row

## Review panel

👉 **Decide:** none — approve if reading the row before the claim is the whole fix.
**Changed by review:** own session excluded; the check after the claim tested; a lapsed owner hold answers `Renewed`.
📍 relais · 1 phase · 833 words · next: Phase 1: failing tests, then the check before the claim. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt).
**Verdicts:** round 1 4 approve-with-changes, round 2 4 approve; codex approve-with-changes (1 high, applied), backend re-run approve; 0 carried; words 621 → 833 (×1.34; growth fixes wrong statements, exempt).

## Picture

```
 renew(mac, "mac-t1"); row names "homelab-t1", hold none or lapsed

 today                                 after
 claim (mac-t1 holds the row)          read row: names homelab-t1
   <- homelab-t1 renews: Held, Lost      -> Lost, nothing claimed
 read row: names homelab-t1            <- homelab-t1 renews: Renewed
                                          (lapsed) or Claimed (released)
 give back -> Lost
```

The owner's renewal no longer meets the loser's passing claim.

## Goal

After a `Lost`, each later drive pass of the losing node calls `renew` again.
On the claim path (the session holds no lease on the row) it claims the row,
reads it, sees another node's session named, and gives the claim back. While it
holds that claim, a renewal by the session the row names is answered `Held`,
so the owner's node says `lease lost` once for a session that is fine.

`renew` already read the row before it claims. When that row names a session
another node launched, `renew` answers `Lost` naming that session without
claiming. The check after the claim stays, for a row that changed in between.

## Non-goals

- Taking over a lapsed lease, or fencing the old session: ticket
  `jade-grouse`. Its takeover moves the row to the taker, so this check, which
  reads the row, follows it.
- The wording of `lease lost` in `drive/fleet.rs`: ticket `dual-elm`.
- The start path (`hand_over`, `node::claim_ticket`): `start_bar` filters a row
  another node launched before any claim there.
- The resumed path (the session still holds the row): unchanged, it gives its
  lease back before `Lost`.

## Code review
- relais: backend, lang:rust (unix, tui left out: no command or flag changes; the one output change is the holder named, see Behaviour)

## Behaviour

- `renew` for a session holding no lease on a row that names a session another
  node launched, other than `session` itself, answers
  `Lost { holder: Principal::operator(<that session>) }` and makes no claim and
  no release: the row's hold and record are unchanged. A row naming `session`
  under another node name is claimed and rewritten as today.
- A row whose other holder's hold is still live and that names another node's
  session now answers `Lost` naming the row's session; before, it named the
  hold's holder. The two differ under a task scope (`task:<scope>` before), or
  while another session holds the row without having written it (a hand-over
  between its claim and its check); the `lease lost` line then names the row's
  session, and the tick may say it once more for that ticket. Accepted.
- A row that names no other node's session is claimed as today, and the check
  after the claim still gives back a claim on a row that changed in between.

## Features

- `share-state-between-nodes`: the renewal Rule says that a row naming another
  node's session is reported lost without a claim on the claim path.

## Phases

- [x] Phase 1 — a failing test first, then the check before the claim:
  `crates/greenlift/tests/fleet_claim.rs`,
  `crates/greenlift/src/shared_state/tick.rs`,
  `features/share-state-between-nodes.md`, `docs/shared-state.md`,
  `changes/renew-claims-no-peers-row.md`,
  `docs/programmes/fleet-orchestrator/true-donkey-a-losing-node-s-pass-claims-and-gives-back-a-row.md`

## Decision log

- 2026-12-29 — skip the claim rather than make the owner's renewal retry: the
  owner cannot tell a passing claim from a real taker, and the losing node
  already holds the row it needs to decide. decided-by: agent (ADR-0080).
- 2026-12-29 — settled here, not in `jade-grouse`: that ticket is blocked, and
  the check reads the row, so a takeover that rewrites the row keeps it right.

## Verification

- Phase 1, the owner renews in that moment: on a `FakeState`, `homelab`
  launches `t1`, the hold lapses; a `before_next_release` hook renews
  `homelab-t1`; `renew` for `mac-t1` → `Lost` naming `homelab-t1`; the hook
  did not run; immediately afterwards the entire row (epoch, expired hold,
  and written record) equals its snapshot before the losing renewal, and
  `renew` for `homelab-t1` answers `Renewed`. → observed
  (`the_owner_renewing_while_a_losing_pass_runs_is_not_lost`).
- Phase 1, update the existing
  `a_renewal_on_the_peers_lapsed_row_is_lost_and_holds_nothing` regression:
  rename it to describe preserving the peer's expired hold and replace its
  `hold.is_none()` assertion with equality of the entire row before and after
  the losing renewal. → observed, now
  `a_renewal_on_the_peers_lapsed_row_is_lost_and_leaves_the_row_alone`.
- Phase 1, explicitly released peer: release `homelab-t1` with
  `RowChange::Keep` before the losing renewal; assert the losing renewal
  leaves the entire row unchanged and the owner's next renewal is `Claimed`.
  → observed.
- Phase 1, the test before the fix → it fails with the hook seeing `Lost`. →
  observed: `left: Some(Lost { holder: … "mac-t1" })`, and the lapsed and
  released tests failed on the epoch (3, not 2): the passing claim; 17 others
  passed.
- Phase 1, a live hold by a third session: `mac-t1` holds a row naming
  `homelab-t1`; `renew` for `mac-t2` → `Lost` naming `homelab-t1`, row
  unchanged → observed (added by the implementation review).
- Phase 1, no claim at all: a `before_next_claim` hook is not run by `renew`
  for `mac-t1` on that row → observed, as a flag the hook would set rather
  than a panic.
- Phase 1, the row changes in between: on an empty `FakeState`, a
  `before_next_claim` hook has `homelab` launch `t1` and release it with
  `RowChange::Keep`; `renew` for `mac-t1` → `Lost` naming `homelab-t1`; the row
  has no hold and its record still names `homelab-t1`. → observed; with the
  check after the claim disabled, this test alone fails.
- Phase 1, own session under another node name: the row names `mac-t1` with node
  `homelab` and an explicitly released hold (`hold: None`);
  `renew` for `mac-t1` on `mac` answers `Claimed`, and
  the row then names node `mac`. → observed.
- Command: `cargo test -p greenlift --features conformance --test fleet_claim`
  → all pass; `cargo test -p greenlift --features conformance --lib shared_state` → all pass.
  → observed on the final tree: 21 passed; 62 passed. The drive's own tests
  (`--bins drive::fleet`, the one production caller): 15 passed.

## Outcome

`renew` reads the row before it claims: a session holding no lease on a row
that names another node's session is answered `Lost` without a claim, so the
owner's renewal never meets a passing claim. Seen on a `FakeState` only; a node
on an older build still makes the passing claim until it is upgraded.

## Implementation review

- implementation-review (opus): approve-with-changes, Delta approve; feature Rule fixed, third-session test added, plan closed here; 142k tokens, 82 s.
- code-review-backend (sonnet): approve-with-changes, Delta approve; third-session test added; 83k tokens, 47 s.
- code-review-language, rust (sonnet): approve-with-changes, Delta approve; `lost_to` helper, `AtomicBool` flag; 76k tokens, 45 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=c12c79f45c0e -->
