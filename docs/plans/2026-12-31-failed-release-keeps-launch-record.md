---
status: done
branch: prog/fleet-orchestrator/misty-circle-a-launch-that-cannot-release-its-claim-keeps-its
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/misty-circle-a-launch-that-cannot-release-its-claim-keeps-its
plan-id: p-01MB637N6NZ0BCE4WJMJ8551RQ
---
# A failed release keeps the launch record

## Review panel

📍 relais · 5 phases · 4 releases · 3 merge candidates · 864 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve, 2 approve-with-changes; 4 carried; words 659 → 864 (×1.31; growth from a high and statement fixes). Codex (high) approve-with-changes, 1 medium carried.
👉 **Decide:** none — approve if a launch that keeps an unconfirmed claim's record beats one that hides it.
**Changed by review:** both exits tested; "record kept" said only when it exists; `release` retry keeps `--session`.
📄 Full reviews: [reviews](2026-12-31-failed-release-keeps-launch-record.reviews.md)

## Picture

```
 hand_over: claim -> S         stop before S starts
 ---|-------------------------|----------------------------
    | record of S written     | release S's claim:
                              |  released, not held -> delete record
                              |  failed -> keep record, say so;
                              |    the next drive pass frees it
```

A launch that fails to release a claim file keeps the record of the session holding it.

## Goal

When `greenlift programme launch` stops before its session starts and cannot
release the claim it handed to the new session id, it keeps that session's
launch record and says so. The claim then stays with a session that has a
record, so the next drive pass reads the launch as ended (no session process,
no launcher) and releases the claim, and `greenlift programme launches` lists
it. Today the record is deleted and the claim is held, unlisted, until its
hold runs out.

## Finding

`crates/greenlift/src/cli/programme/launch.rs` has two exits after
`hand_over` that release the session's claim and then delete the record
unconditionally:

1. a signal read at `deferred.last_read()` (named by the ticket):
   `target.release(..)` then `forget_record(..)`. The line drops
   `; claim released` when the release failed, but nothing says the claim is
   still held.
2. a launcher that cannot spawn, in `start`: `target.release(..)` then
   `forget_record(..)`, and `say_not_started` says "the claim was released"
   whether or not it was.

`release_claim` in `crates/greenlift/src/cli/programme/hold.rs` returns a bool that reads `false` both for a
claim already gone (SessionEnd deleted it, or another session holds it) and
for a store error (the claim lock busy past `LOCK_WAIT`, an I/O failure). The
launch cannot tell the two apart.

## Non-goals

- The other release sites (pause refusals, the tick-driven refusal, the
  leftover release after a waited session): they delete no launch record.
  The hand-over's take-back and `Vanished` releases in `hold.rs` do delete
  it after a failed release; that case is left to a follow-up ticket (see
  Outcome).
- Retrying the release, or a longer lock wait.
- A failed give-back of the shared hold after the claim file is deleted: it is warned and lapses with its lease.
- Changing how the drive judges a record with no live process.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- `crates/greenlift/src/cli/programme/hold.rs` gains `release_claim_said`, returning `ClaimRelease::Released`,
  `NotHeld` (absent, or held by another session) or `Failed` (store error,
  with the existing warning line said). `release_claim` becomes
  `release_claim_said(..) == Released`, so its callers do not change.
- `Target::release_said` wraps it.
- Interrupt exit: on `Failed` the record is kept, and the launch says
  `greenlift: <id> not launched: interrupted; no session was started; the release of the claim of <session> could not be confirmed; its launch record is kept for the next drive pass`
  and `next: greenlift programme release <slug> <id>[ --dir <dir>] --session <session> && <reclaim> && <retry>`.
  `Released` and `NotHeld` keep today's lines and delete the record.
  At both exits, "its launch record is kept for the next drive pass" is said only when the record file exists; otherwise `no launch record was written; a claim still held expires on its own`, or, when the check itself fails, `its launch record could not be checked (<error>); a claim still held expires on its own`. The wording says "could not be confirmed", never that the claim is still held: a store error can follow the claim file's deletion (Codex's carried finding).
- Spawn failure: on `Failed` the record is kept, and the line ends
  `; the release of the claim of <session> could not be confirmed; its launch record is kept for the next drive pass`
  instead of `; the claim was released`; the `next:` line starts with the
  same release command. Exit codes are unchanged.
- The drive pass that releases a kept record's claim also raises an `Ended` event for an open ticket, judged as any launch that ended with no report, a cluster spawn failure included. This is accepted.
- `release_command` in `crates/greenlift/src/cli/programme/session.rs` keeps an explicit `--session` in the retry it prints on a lock timeout, so following that line still releases the named session.

## Phases

### Phase 1: keep the record on a failed release

- [x] `release_claim_said` and `ClaimRelease` in `crates/greenlift/src/cli/programme/hold.rs`.
- [x] the two exits in `crates/greenlift/src/cli/programme/launch.rs` as above.
- [x] `--session` kept in the `release` lock-timeout retry in `crates/greenlift/src/cli/programme/session.rs`, with a test that holds the lock and reads the printed `next:` line (`a_release_lock_timeout_keeps_the_session_in_its_retry`).
- [x] tests in `crates/greenlift/tests/programme_launch.rs`:
  - a signal during the held fast-forward, with the claim store's lock held
    by the test across the release: exit 143, the warning and the kept-record
    line are said, one launch record remains naming the new session, and the
    claim is still held by that session (`a_failed_release_at_a_signal_keeps_the_record`). After the lock is let go, `greenlift programme launches` lists the session and one drive pass releases the claim.
  - `a_failed_release_at_a_failed_spawn_keeps_the_record`: the launcher cannot spawn and the lock is held across the release: the kept-record line and the release command are said, and the record remains.
  - `an_unconfirmed_release_says_whether_the_record_is_there` (unit, `launch.rs`): the no-record and kept-record wording.
  - the existing `a_signal_in_a_held_local_step_is_said_at_once_and_releases_the_claim`
    still passes (record deleted on a good release).
- [x] a release note fragment, `changes/failed-release-keeps-launch-record.md`.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| new tests | `cargo test -p greenlift --test programme_launch -- a_failed_release` | 3 tests (the 2 new ones and the older pause test) pass: record kept, line said at both exits, drive pass releases the claim | passed, within the 13-test run below, on `4b1decdc0`, after `b33a33622` (a feature-file line only), and again on the tree rebased onto `3a9658dc27` (glib-cider merged): 13 passed |
| retry keeps the session | `cargo test -p greenlift --test programme_launch -- a_release_lock_timeout` | 1 test passes: the `next:` line ends `--session <s>` | passed, within the same run |
| old signal tests | `cargo test -p greenlift --test programme_launch -- signal` | pass unchanged | passed: `-- a_failed_release a_release_lock_timeout signal` ran 13 tests, 13 passed, 42 filtered out |
| hold unit tests | `cargo test -p greenlift --bin greenlift hold` | pass | 81 passed; again passed on the rebased tree |
| no-record wording | `cargo test -p greenlift --bin greenlift an_unconfirmed_release` | 1 test passes | 1 passed |
| lint | `cargo clippy -p greenlift --all-targets -- -D warnings` | clean | clean; relais run `run-663edce655940-c252` also verified the full suite (accepted) |
| piloted | the new tests drive the real binary on a fixture repository, with the real claim lock held | stderr shows the kept-record line and `next: greenlift programme release` | asserted verbatim: `t2 not launched: interrupted; no session was started; the release of the claim of <session> could not be confirmed; its launch record is kept for the next drive pass` and `next: greenlift programme release p t2 --dir <repo> --session <session> && greenlift programme claim p t2 …` |

## Implementation review

- implementation-review (opus): round 1 approve-with-changes (1 blocking plan record, 2 medium plan, 1 low); Delta and confirming Delta approve-with-changes; plan items fixed here; feature drift fixed; feature line 226 clause listed as a leftover for the fold to file (deliberate: after the confirming Delta). ~214k tokens, ~165 s.
- backend (sonnet): approve-with-changes, then approve; two medium (hand-over release sites; kept cluster record spends a bump) judged acceptable to ship, listed as leftovers for the programme's fold to file as afk tickets. ~155k, ~148 s.
- lang:rust (sonnet): approve-with-changes, then approve; forget in match arms and `try_exists` fixed. ~75k, ~50 s.
- tui (sonnet): approve-with-changes, then approve; wording fixed; long line deliberate: keeps the one-line `; …` suffix slot. unix (sonnet): approve. ~130k, ~63 s.

## Outcome

Implemented by relais run `run-663edce655940-c252` (sonnet, accepted), then review fixes by hand. Left as leftovers for the fold to file as afk tickets: the hand-over take-back and `Vanished` releases in `hold.rs` still delete the record after a failed release; a kept cluster record after a failed spawn reads as a cluster start (spends a bump, counts as a seat until a pass frees it); `features/work-programme-tickets.md` line 226 should add "unless the release of the claim fails".

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=d2a5cceb8c21 -->
