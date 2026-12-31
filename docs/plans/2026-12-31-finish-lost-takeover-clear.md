---
status: done
branch: prog/fleet-orchestrator/sinewy-tavern-a-claim-killed-between-its-grant-and-the-clear-k
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/sinewy-tavern-a-claim-killed-between-its-grant-and-the-clear-k
plan-id: p-01MB5TSGXXE4614JBDNFKAWBMB
---
# Finish a lost takeover's clear

## Review panel

📍 relais · 1 phase · 858 words · next: Phase 1. Panel: backend, lang:rust, tui, unix.
👉 **Decide:** none — approve if clearing under the claim's own grant, or keeping its hold, is enough.
**Changed by review:** hold kept on a refused or unanswered clear; no false "still names"; claim's own failed clear keeps its hold.
**Verdicts:** 4 approve-with-changes; 9 carried (round 2, all fixed in code); words 599 → 858 (×1.43); codex not run.

## Picture

```
claim hits its wall -> read the row back
  our grant, no S -> "taken over from N (S)"         (as before)
  our grant, S    -> resume our grant, clear S       (new)
     cleared      -> "taken over from N (S)"
     refused      -> "was not taken over ... (S): <why>", hold kept
     no answer    -> "may have been taken over ...", hold kept
     row changed  -> nothing
cleared: the pass releases, any node starts it
kept: the hold lapses, the row is open to a takeover again
```

The pass finishes the clear the killed claim did not, or keeps its hold.

## Goal

A takeover claim killed after the primary granted it and before it cleared
the old session from the row must not leave the ticket barred. Today the pass
then releases its claim (`programme release`, `RowChange::Keep`): the row has
no hold and still names the old node's session, `open_to_takeover` needs a
hold, so `start_bar` answers `OnNode` on every node, for good. Measured: with
this branch's tests and no fix, a second Mac's tick says `p t1 is running on
homelab` and launches nothing.

## Non-goals

- `--steal`, the claim's wall and the next pass's retry stay as they are.
- A whole drive killed during its claim: its pass session's hold is left
  live, lapses after its TTL, and the row is then open to a takeover again
  (`open_to_takeover` holds on a lapsed hold), so nothing is stuck; not
  changed here.
- The claim process (`node::claim_ticket`) changes in one place: when its
  own `clear_session_of` errors it no longer gives the hold back, which would
  leave the old session named with no hold; the hold lapses and the row
  reopens.

## Code review

- relais: backend, lang:rust, unix (tui left out: one stderr line gains a reason, no screen)

## Behaviour

In `Pass::settle_lost_takeover` (`drive/fleet.rs`, renamed from `say_lost_takeover` at implementation review), when the read-back row is
this claim's grant and still names the old session (`LostTakeover::NotCleared`),
the pass calls the new `tick::finish_takeover` before the pass's release:

- It builds the pass session's token from the row (`lease_of`, which resumes a
  lapsed hold nobody took), refuses any epoch but the row's, and clears the old
  session with `clear_session_of` under it. `LeaseLost` (someone took it since)
  is `false`, not an error. A row that already names no session under this
  grant (the killed claim's write landed late) counts as cleared.
- Cleared: the drive says `hold::taken_over_line`, as for a claim that had
  cleared it.
- Refused: `was not taken over: the row still names <node> (<session>): the
  clear could not be finished: <error>`, then `next: after the hold lapses,
  greenlift programme drive <slug>` (the kept hold bars every node until then). A
  refusal is returned inside the call's `Ok`, so it does not mark the primary
  unread.
- No answer (past the deadline, or `Unreachable`, which marks the primary
  unread as every shared call): `may have been taken over from <node>
  (<session>): the clear did not answer`, then `NEXT_CHECK_PRIMARY`.
- `false` (the hold or the row changed since the read back): nothing, as for
  a row naming a third session.
- Refused or no answer, the pass does not release this claim: `claim`
  (`drive/start.rs`) leaves the id out of `unlaunched`, and its error says the
  hold is kept until it lapses. The hold lapses after its TTL and the row,
  still naming the old session, is open to a takeover again.

## Phases

- [x] Phase 1 — finish the clear, with tests:
  `crates/greenlift/src/shared_state/tick.rs`,
  `crates/greenlift/src/shared_state/node.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`,
  `changes/finish-lost-takeover-clear.md`, the `was not taken over` and
  `may have been taken over` rows of `docs/cli.md`, Takeover in `docs/shared-state.md`, and
  `features/share-state-between-nodes.md`; then the ticket file is closed with
  its Resolution.

## Decision log

- 2026-12-31 — clear under the claim's own grant rather than release the grant
  some other way: the ticket names both, and the clear is what the claim would
  have done, so the row reads as any finished takeover (session none, the old
  node, attempts and failed day kept). decided-by: agent (ADR-0080).
- 2026-12-31 — after round 1 the body grew 599 → 803 words (×1.34): the high
  finding (keep the hold when the clear is refused or unanswered) and fixes to
  lines that could be false are exempt; the claim's own failed clear joins the
  change because it leaves the same permanent bar. decided-by: agent (ADR-0080).

## Verification

- Input: `cargo test -p greenlift --bin greenlift -- fleet::tests` on 7ddfd1590.
  Expected: every test passes, the eight new ones among them. Actual: 63 passed.
  The new tests, on the in-memory primary with a claim granted and then answered
  `TimedOut` before its clear: `a_claim_lost_before_the_clear_has_the_pass_finish_it`
  (the `taken over` line; after the release no hold and no session),
  `a_claim_lost_before_the_clear_leaves_the_ticket_startable` (another Mac
  launches it), `a_clear_the_pass_cannot_finish_keeps_the_hold_until_it_lapses`
  (resumes refused: the line with its reason, no outage, hold kept; past the TTL
  another Mac launches it), `a_clear_that_does_not_answer_says_it_may_have_taken_over`,
  `a_row_taken_before_the_clear_leaves_nothing_to_say`,
  `a_row_taken_between_the_resume_and_the_clear_leaves_nothing_to_say`,
  `a_clear_the_killed_claim_lands_late_is_a_takeover`,
  `a_takeover_claim_whose_own_clear_fails_keeps_its_hold`.
- Input: `cargo test -p greenlift --lib -- shared_state` on 7ddfd1590. Expected:
  pass, with the three `unclear_takeover` line tests. Actual: 65 passed.
- Red before the fix: the first three tests failed on the unchanged code; a
  second Mac's tick said `p t1 is running on homelab` and launched nothing.
- Mutations, each restored after: dropping the call to `finish_takeover` fails
  three tests; the old `node.rs` give-back plus an always-releasing pass fail
  three; removing `cleared_under` fails the late-clear test; removing the
  `LeaseLost` arm fails the between-resume-and-clear test.
- Limit: no real claim process killed at its wall, and nothing run against the
  deployed primary (kind-camera and sparse-boot cover that). A read back the
  primary does not answer still releases (a claim file may exist on this node),
  so a grant left uncleared there can still bar the ticket: a `holds-until:`
  comment marks it and it is a leftover of this ticket. A hand-launched row
  opens 8 hours after the claim, not after the 30-minute TTL.

## Implementation review

Round 1, tree bcf89dad74c4: implementation, backend, unix approve-with-changes, lang:rust approve-with-changes (116k/57 s, 82k/63 s, 71k/60 s, 67k/53 s); fixed: rename to `settle_lost_takeover` and `ClaimAfter`, `claim` doc, typed refusal, kept-hold line.
Deliberate: overruled by agent — the unread read-back release stays (lang:rust high, backend, implementation): keeping it would strand a claim file; holds-until comment, leftover filed by the fold. Deliberate: a same-session retry waits for the kept hold (backend).
Delta, tree 2bf5c87d1897: lang:rust approve (24k/28 s); implementation, backend, unix approve-with-changes, fixed: the claim's line carries its cause, `may have been` on `Unreachable`, none on `LeaseLost`, three unit tests.
Confirming delta, tree b1941a80025d: backend, unix approve (29k/16 s, 25k/16 s); implementation approve-with-changes, 1 blocking (`_ =>` arm), fixed in 7ddfd1590; delta on tree 412cbe2324df approve-with-changes, resolved; plan record fixed here.

## Full reviews (reference)

- Round 1, backend: approve-with-changes, 1 high, 1 medium, 1 low, all accepted (53k, 65 s).
- Round 1, lang:rust: approve-with-changes, 1 high, 2 medium, 1 low; 1 (high) accepted for a refused or unanswered clear, not for the unread read back; 2 covered by unix; 3, 4 accepted (45k, 75 s).
- Round 1, tui: approve-with-changes, 1 medium, covered by unix#1 and unix#2 (31k, 29 s).
- Round 1, unix: approve-with-changes, 2 medium, both accepted (31k, 42 s).
- Round 2, backend: approve-with-changes, 3 low, carried: the refused path's `next:` line, the hand-launch delay, the unread read-back residual (75k, 53 s).
- Round 2, lang:rust: approve-with-changes, 1 medium, 2 low, carried: tests for a late-landed clear and a `LeaseLost` write; the test name (63k, 42 s).
- Round 2, tui: approve-with-changes, 1 medium, carried: `next: after the hold lapses, greenlift programme drive <slug>` (39k, 19 s).
- Round 2, unix: approve-with-changes, 1 low, carried: a hand-launched row opens after 8 hours (41k, 13 s).
- codex: not run (ticket session).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=7ca7361ad936 -->
