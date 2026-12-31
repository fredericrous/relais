---
status: done
branch: prog/fleet-orchestrator/mystic-rabbit-a-timed-out-takeover-whose-row-cannot-be-read-ba
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/mystic-rabbit-a-timed-out-takeover-whose-row-cannot-be-read-ba
plan-id: p-01MB71DRGKY8H0H7KKFEPVK5KB
---
# Keep the hold of an unread takeover

## Review panel

📍 relais · 1 phase · 662 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 3 approve-with-changes, 1 approve; 2 carried; words 504 → 662 (×1.31).
(pending)
👉 **Decide:** none — keeping the hold and dropping the claim file is enough.
**Changed by review:** test 1 now makes the release; local claim key; durations in the suffix.

## Picture

```
claim hits its wall -> read the row back
  read ok    -> as today (finish the clear, or release)
  NOT read
     today:  release -> no hold, old session named = barred
     new:    delete this node's claim file only
             keep the shared hold -> it lapses -> row opens
  clear refused or unanswered (hold already kept)
     new:    delete this node's claim file too
```

An unread row keeps its shared hold and loses only this node's claim file.

## Goal

A takeover claim that reached its wall, whose row cannot be read back, must not
leave the ticket barred on every node. Today `Pass::settle_lost_takeover`
(`crates/greenlift/src/cli/programme/drive/fleet.rs`) answers
`ClaimAfter::Release`: once the primary is back, the release gives back the hold
of a row that may still name the old node's session, and `open_to_takeover`
needs a hold.

## Non-goals

- `--steal`, the claim's wall, `claim_ticket` and the read-back stay as they are.
- A read that answers with no row, or with a row that is not this claim's, still
  releases.

## Code review

- relais: backend, lang:rust, unix (tui left out: one stderr suffix is reworded)

## Behaviour

- On the unread path `settle_lost_takeover` returns `ClaimAfter::Keep`, and the
  `holds-until:` comment there goes.
- `ClaimAfter::Keep` (all three of its paths) has `claim` (`drive/start.rs`)
  delete this pass's claim file, and nothing shared, through a new
  `Pass::drop_claim_file` (`drive/steps.rs`): `claim::Store::claims_of` the
  pass session, then `lock_for_release` and `release` under the local key the
  file was found under (never the shared repo key, which would find none). A
  store error is one warning, `could not delete the claim file of <id>:
  <error>; it counts against the host cap,
  and this node cannot claim the ticket, until its hold ends, up to 8 hours`:
  the file then
  holds for 8 hours, and until then this node cannot claim the ticket, though
  another can once the shared hold lapses.
- A hold the claim took lapses (30 minutes; 8 hours from the claim for a
  hand-launched row the claim did not clear), and the row is open again: a
  takeover when it names the old session, a start that never ran when the clear
  had landed. A claim the primary never granted left no hold, so the next pass
  tries at once.
- The claim's error suffix reads `; a pass tries again, after any hold it took
  lapses (30 minutes, or 8 hours for a hand launch)`.
- `docs/shared-state.md` says every path that deletes a claim file gives the
  lease back; it gains this one exception.
- The `docs/cli.md` row for `the claim did not answer and the primary was not
  read` says that any hold the claim took is kept until it lapses, and only
  this pass's claim file is deleted.

## Features

- `features/share-state-between-nodes.md`: the takeover rule gains the kept
  hold on an unread primary and the claim-file delete.

## Phases

- [x] Phase 1 — `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`, tests in
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`, a fragment
  `changes/keep-hold-unread-takeover.md`, `docs/cli.md`, `docs/shared-state.md`,
  `features/share-state-between-nodes.md`, then the ticket file is closed with
  its Resolution.

## Decision log

- 2026-12-31 — keep the shared hold and delete the claim file, rather than one of
  the two the ticket names: keeping alone strands a claim file, releasing alone
  can bar the ticket for good; together neither cost stays. The price is that a
  takeover that did clear waits out its hold instead of restarting on the next
  pass, with the primary unread at that moment anyway. decided-by: agent
  (ADR-0080).

## Verification

- `cargo test -p greenlift --bin greenlift -- fleet::tests`: all pass. Three
  new tests on the in-memory primary, each red without the change:
  1. claim granted, not cleared, primary unread: the primary recovers, the test
     makes the pass's release only if the walk left the claim in `unlaunched`
     (the test walk never calls `release_unlaunched`), and once the hold lapses
     another Mac launches the ticket;
  2. claim completed, primary unread: no claim file left, the shared hold kept,
     the claim error ends with the new suffix;
  3. claim file written, old session still named, clear refused: no claim file
     left for the pass, the shared hold kept.

Actual, on the final code:

- `cargo test -p greenlift --bin greenlift -- fleet::tests`: 67 passed. `-- programme::drive`: 339 passed.
- Unread path returning `Release` again: 3 failed (`an_unread_takeover_keeps_its_hold_until_it_lapses`, `..._drops_only_the_passes_claim_file`, `a_claim_file_that_cannot_be_deleted_is_warned_and_the_hold_kept`).
- Claim-file delete removed: 3 failed (`a_refused_clear_drops_the_passes_claim_file_and_keeps_the_hold` and the last two above).
- Four tests, not three: the fourth covers the failed delete. Nothing run against the deployed primary.

## Implementation review

Round 1, tree 68fc673d661b: implementation, backend, lang:rust, unix approve-with-changes (109k/75 s, 77k/55 s, 55k/41 s, 62k/36 s).
Fixed: exhaustive match, warning wording, failed-delete test, plan records. Delta, tree 21623a47fb7f: backend, lang:rust, unix approve.
Delta implementation approve-with-changes (49k/41 s): plan records only, written here (results, tick, Features, warning text).

## Full reviews (reference)

- Round 1, backend: approve-with-changes, 4 medium, 1 low, all accepted (81k, 116 s).
- Round 1, lang:rust: approve-with-changes, 1 high (test 1 passed without the change), 1 low, accepted (64k, 148 s).
- Round 1, tui: approve-with-changes, 1 medium, 2 low, accepted (33k, 34 s).
- Round 1, unix: approve, 2 low, accepted (31k, 32 s).
- Round 2, backend: approve-with-changes, 2 low, carried: the tui left-out reason, a `docs/cli.md` row for the new warning (35k, 37 s).
- Round 2, lang:rust: approve-with-changes, 1 low, carried: select the claim by slug and id (33k, 34 s).
- Round 2, tui: approve-with-changes, 1 low, carried: the warning says up to 8 hours (21k, 17 s).
- Round 2, unix: approve (23k, 18 s).
- codex: approve, no findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=77cda10cb52b -->
