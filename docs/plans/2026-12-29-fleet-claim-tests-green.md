---
status: active
branch: prog/follow-ups/quirky-button-repair-red-main-fleet-claim-lease-tests-since-6d
repos: [relais]
adrs: []
ticket: relais:follow-ups/quirky-button-repair-red-main-fleet-claim-lease-tests-since-6d
plan-id: p-01MB1EQFMHN31PHPKZ5B1ZWP0Y
---
# Fleet claim tests green

## Review panel
📍 relais · 2 phases · 1 release · 1 merge candidate · 565 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve, 2 approve-with-changes; 3 carried; words 454 → 565 (×1.24).
👉 **Decide:** none — approve if a release should again keep a hold its own session re-claimed.
**Changed by review:** row read before resume; expiry asserted; a second race test (carried).

## Picture

```
release(), Keep: release_ticket(token e1) answers LeaseLost
  |
  +-- row read shows e2 -> Err(LeaseLost), no resume, expiry unmoved
  |
  +-- resume(token e1) answers epoch e1   (lapsed, nobody took it)
  |       -> release it  -> Released            (unchanged)
  |
  +-- resume(token e1) answers epoch e2   (claimed again after that read)
  |       today: releases e2 -> Released        WRONG
  |       after: falls through -> Err(LeaseLost)
  |
  +-- resume refused                      (taken or released)
          -> NotHeld, or Err when re-claimed    (unchanged)
```

The row's epoch, then the resumed epoch, decide whether the hold is the old one.

## Goal
Main is red on Ubuntu and Windows: four tests of
`crates/greenlift/tests/fleet_claim.rs` fail since 6d0abbf1e (PR #1634).
Turn them green by fixing the one product regression among them and by
bringing the other three up to the takeover rules #1634 decided.

## Non-goals
The takeover rules themselves (which leases lapse, who may take them) stay as
merged. Why #1634's gate let the failures through is filed by the fold, not
fixed here.

## Code review
- relais: backend, lang:rust, unix (tui left out: no new wording; one existing warning returns)

## Behaviour
- `release` with `RowChange::Keep` of a hold the same holder claimed again since
  the row was read answers `LeaseLost` and leaves the hold and its expiry: after
  the refused release the row is read first, and a newer epoch returns without
  calling `resume`, which would extend the newer hold.
- A resumed hold is released only when `resume` answers the token's own epoch (a
  hold that lapsed with nobody taking it). A newer epoch from `resume`, a claim
  made between the read and the resume, is also `LeaseLost`.
- On that claimed-again path a claim release again prints the existing
  `lease_lost: ... it ends by itself` warning on stderr (main is silent there).
- Everything else behaves as merged by #1634.

## Cause, per test
| test (`fleet_claim.rs`) | cause | change |
|---|---|---|
| `a_hold_claimed_again_under_the_give_back_is_an_error` | product: `give_back_as_held` resumes on any `LeaseLost`, and `resume` accepts an older epoch of the same tenure | `tick.rs` |
| `a_give_back_of_a_lapsed_hold_is_not_held_and_changes_nothing` | stale test: #1634 releases an ended session's lapsed hold | expect `Released`, no hold, record unchanged; rename to `a_give_back_of_a_lapsed_hold_releases_it_and_keeps_the_record` |
| `a_session_that_ended_unfolded_is_not_started_by_the_peer` | stale test: it models "ended" as a lapse, which is now a takeover | the cluster releases the hold first |
| `a_claim_on_a_row_another_node_ran_is_given_back_and_names_it` | stale test: a row already naming a peer is now refused without a claim, and a lapsed tick row is taken over | the peer starts and ends between the read and the claim (`before_next_claim`), so the give-back still runs |

## Phases
- [ ] Phase 1 — read the row before `resume`, release only the token's own epoch,
  and say so:
  `crates/greenlift/src/shared_state/tick.rs`, `docs/shared-state.md`
- [ ] Phase 2 — the three stale tests, and in
  `a_hold_claimed_again_under_the_give_back_is_an_error` advance the clock after
  the re-claim and assert the expiry is the one the re-claim set:
  `crates/greenlift/tests/fleet_claim.rs`

## Decision log
- 2026-12-29 — no `changes/` fragment: the regression is in #1634's unreleased
  behaviour, already described by `changes/lapsed-lease-takeover.md`.

## Verification
- Both phases: `cargo test --no-fail-fast -p greenlift --test fleet_claim --test fleet_takeover`
  → before: 4 failed in `fleet_claim`; after: 0 failed.
- Phase 1 alone, existing assertions unchanged: `a_hold_claimed_again_under_the_give_back_is_an_error`
  goes green → proves the product fix.
- After the merge: the push-to-main run's `test (ubuntu-latest)` and
  `test (windows-latest)` conclude `success`.

## Full reviews (reference)
- backend: r1 approve-with-changes (62k, 121 s): scope LeaseLost to Keep, read the row before resume, rename test 2 (all applied). r2 approve (36k, 23 s): state the read-to-resume window (carried).
- lang:rust: r1 approve-with-changes (52k, 95 s): resume extends the newer hold, rename (applied). r2 approve-with-changes (48k, 39 s): add a test for a claim made just before the resume (carried into implementation).
- tui: r1 approve-with-changes (30k, 38 s): the warning returns, the expiry (applied). r2 approve-with-changes (23k, 19 s): the window wording (carried).
- unix: r1 approve-with-changes (41k, 33 s): row read first, --no-fail-fast (applied); a swallowed resume error (not this fix, a leftover). r2 approve (21k, 15 s).
- codex: not run (a ticket session).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=46837d442607 -->
