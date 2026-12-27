---
status: done
branch: prog/fleet-orchestrator/fine-armor-a-hand-over-past-its-deadline-writes-no-row
repos: [relais]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/fine-armor-a-hand-over-past-its-deadline-writes-no-row
plan-id: p-01MAVZWXMKEQ7TD0B83JMM30DV
---
# Late hand-over writes nothing

## Review panel
👉 **Decide:** none — approve if a second claim by the same session is a good enough fence.
**Changed by review:** silent give-back on both paths; a test for the first check and for the row clear; SIGINT named under Non-goals.
📄 Full reviews: [reviews](2026-12-27-late-hand-over-writes-nothing.reviews.md)
📍 relais · 1 phase · 1 release · 1008 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve, 2 approve-with-changes; 2 carried; words 794 → 1008 (×1.27). codex (gpt-6-astra) approve-with-changes, 2 medium carried.

## Picture

```
 launch                        call left behind           primary
   | -- hand over ------------> release the driver ------> ok
   |                            claim (slow) ............>
   | 5 s pass: abandon
   | -- withdraw: claim again, clear, release -----------> epoch + 1
   | says so, starts nothing        |
   |                            abandoned? yes --> gives back, stops
   |                            write already sent -----> refused: old epoch
```

The launch that stops waiting tells the call to stop, and its own claim makes
any write already on its way stale.

## Goal

A ticket hand-over that passes its deadline can write the shared row afterwards,
and the ticket then names a session that never ran. After this change such a
hand-over leaves no row naming that session, and the drive pass says what happened.

## Non-goals

- The 5 s deadline, and the primary itself: its fence (every claim raises the
  epoch, a write under an old epoch is `LeaseLost`) already holds.
- A primary that answers neither the hand-over nor the withdrawal. A write can
  land there and nothing can undo it; the warning says so. This node can start the ticket
  again once the hold lapses.
- A SIGINT or SIGTERM during the hand-over or the withdrawal: the launch dies with the
  default action, withdraws nothing and says nothing, and a write already sent can land.
- The other callers of `within`: a renewal or a release that lands late does
  what its caller wanted.

## Code review

- relais: backend, lang:rust (unix, tui left out: one stderr line changes, no command or flag)

## Behaviour

- **Told to stop.** `tick::HandOver` carries an `Abandon` flag. The launch raises it
  when `within` has no answer. `tick::hand_over` reads it before it releases the
  driver's lease, before it claims for the session and before it writes the row.
  Raised, it gives back the lease it took and ends with an error nobody reads.
- **A write already sent.** The launch then calls the new `tick::withdraw`, which
  claims the ticket for the same session first. The claim raises the epoch, so a write
  under the earlier lease is refused, whenever it arrives. Under the new lease it
  reads the row, clears the session if the row names it, and releases. When another
  holder has the ticket (the driver, or a peer), it changes nothing. `LeaseLost` on its
  release counts as done: the call's own late claim took the epoch, and that call gives
  the lease back. Then there was nothing to clear, since a row that names the session
  means that claim was already answered.
- **Why both.** The flag covers a claim that lands after the withdrawal; the epoch
  covers a write sent before the flag was raised. A write is sent only after its claim
  was answered, so the withdrawal always comes after that claim.
- **Said.** One stderr line. The pass repeats the launch's first stderr line as
  `failed <id>: …`, which is this one unless the launch warned before the hand-over:
  `greenlift: warning: the hand-over of <repo> <slug> <id> to <session> was abandoned: <why>; no row names it and nothing was started`,
  where `<why>` is the text of `Unanswered` (`the shared state did not answer within 5000 ms`,
  the call died, or no thread).
  When the withdrawal fails or has no answer in 3 s, the line ends instead
  `; the row may still name it until this node starts the ticket again: withdrawing it failed: <why>`.
  The launch then fails with the error and exit status it has today.
- **Quiet give-back.** Neither the abandoned call nor `withdraw` prints, so no line
  comes before the warning; `withdraw` returns its errors, which go into it.
- **A claim that lands after the launch exited** has nobody to give it back. It holds the
  ticket for its 30 minutes, with no row, as any lost holder does.

## Phases

- [x] Phase 1: `crates/greenlift/src/shared_state/tick.rs` (`Abandon`, the three
  checks, `withdraw`), `crates/greenlift/src/cli/programme/hold.rs`
  (`hand_over_shared` takes its deadline and returns the warning beside the error, which
  `hand_over_core` prints, so a test reads the line),
  `crates/greenlift/src/shared_state/fake.rs` (test hooks: before the next
  release, before the next claim, before and after the next fleet write), `crates/greenlift/tests/fleet_claim.rs` (the new field),
  `docs/shared-state.md`, `changes/late-hand-over-writes-nothing.md`, and the
  Resolution in
  `docs/programmes/fleet-orchestrator/fine-armor-a-hand-over-past-its-deadline-writes-no-row.md`.

## Verification

Each test runs `hand_over_shared` with a 100 ms deadline on the fake primary, blocks
the call at one point until the warning is returned, lets it go, waits for its thread to
end (the state's `Arc` count is back to 1), and reads the row:

- blocked before the driver's release lands → the driver's hold is not taken over, no row
  names the session, warning;
- blocked after the driver's release → no row names the session, no hold, warning;
- blocked before the session's claim lands → same;
- blocked before the row write lands → same, the late write refused;
- blocked after the row write landed, before its answer → same, the session cleared by the
  withdrawal;
- the abandoned claim lands between the withdrawal's claim and its release → the first
  form of the warning, no hold once the call ended;
- a peer that claims before the withdrawal → the peer's hold and row stay;
- a primary that answers nothing after the deadline → the second form of the warning.

Then each of the three checks and the withdrawal's claim is removed in turn: a test
that covers it must fail, or the plan says which other guard repeats it.
`cargo test -p greenlift` and `cargo clippy --workspace --all-targets` pass.

## Rollback

Revert the pull request. No stored format changes.

## Stock option

None: the lease epoch is the stock fencing token and this plan uses it. `std` has no
way to cancel a thread blocked on a call, hence the flag.

## Decision log

- 2026-12-27: `features/work-programme-tickets.md` gets a rule for the abandoned hand-over, found by
  the review and not listed in Phase 1. decided-by: agent (ADR-0080).
- 2026-12-27: withdraw with a fresh claim, not with the existing
  `release(ClearSession)`. That one clears the row before it releases, under the same
  epoch as the late write, which can land in between. decided-by: agent (ADR-0080).

## Verification results

Observed on 2026-12-27, on the tree of the commit `fix(programme): say a hold the withdrawal left`:

- `cargo test -p greenlift --bins -- hold::tests`: 21 passed, five times in a row under
  `scripts/under-load.sh 24` on 12 threads, 3.2 s at most. `--test fleet_claim`: 13 passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- Each guard removed alone fails a test: the check before the driver's release
  (`abandoned_in_the_drivers_resume…`), before the claim (`abandoned_after_the_drivers_release…`),
  before the write (`abandoned_before_the_sessions_claim_lands`), the withdrawal's claim
  (`abandoned_before_the_row_write_lands…`), its clear (`abandoned_after_the_row_write_landed…`),
  its `LeaseLost` rule and the late lease's give-back (`a_late_claim_between…`).
- The primary raises the epoch on every claim, the same holder's too: relais-fabric
  `crates/primary/src/lib.rs:200` on `origin/main`, read, not run.
- A withdrawal that clears the row but cannot release adds `, but its hold lasts until it
  expires: <why>` to the first warning (`a_withdrawal_that_cannot_release…`), found by the review.
- `cargo test --workspace --no-fail-fast`: 5576 passed, 1 failed:
  `a_check_printing_ten_megabytes_streams…` in `greenlift-verify`, which this branch does not
  touch. It compares two durations and the load was 12.5; run alone, it passed 5 times of 5.
- relais run `run-6639ed0f59560-824a` ended `budget_exhausted` during its own full suite; its
  candidate was applied by hand and then changed by the review.
- The tests use a 500 ms deadline, not the 100 ms Verification names, for a loaded host.
  The fake also has a hook before the next resume, carried from the plan review.
- Rebased on `aab9cb9c15` (2026-12-27): `hold::tests` 21 passed, `--test fleet_claim` 13 passed, clippy
  exit 0. The full suite was not run again on this base; only documentation changed after these checks.

## Implementation review

- implementation-review: approve-with-changes, 5 findings, then 1 at the Delta, all fixed (169k tokens, 134 s).
- backend: approve-with-changes; `deliberate`: the `eprintln!` in `hand_over_core` has no test, the line itself has (59k, 108 s).
- lang:rust: approve-with-changes; one fixed, no `Handed::Abandoned` with the reason in its doc (64k, 62 s).
- Rebased tree: backend and lang:rust approve (45k, 125 s; 29k, 112 s); implementation-review approve-with-changes, Resolution wording fixed (43k, 72 s).
- Confirming Delta: approve-with-changes (35k, 33 s); `deliberate`: "before each change it makes" skips the driver's lease resume; Behaviour above lists the exact checks.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=c96e93383d66 -->
