---
status: active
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
  `greenlift: <id> not launched: interrupted; no session was started; the claim stays with <session>, whose launch record is kept for the next drive pass`
  and `next: greenlift programme release <slug> <id>[ --dir <dir>] --session <session> && <reclaim> && <retry>`.
  `Released` and `NotHeld` keep today's lines and delete the record.
  At both exits, "whose launch record is kept for the next drive pass" is said only when the record file exists; otherwise the line says the claim stays with <session> until its hold runs out.
- Spawn failure: on `Failed` the record is kept, and the line ends
  `; the claim stays with <session>, whose launch record is kept for the next drive pass`
  instead of `; the claim was released`; the `next:` line starts with the
  same release command. Exit codes are unchanged.
- The drive pass that releases a kept record's claim also raises an `Ended` event for an open ticket, judged as any launch that ended with no report, a cluster spawn failure included. This is accepted.
- `release_command` in `crates/greenlift/src/cli/programme/session.rs` keeps an explicit `--session` in the retry it prints on a lock timeout, so following that line still releases the named session.

## Phases

### Phase 1: keep the record on a failed release

- [ ] `release_claim_said` and `ClaimRelease` in `crates/greenlift/src/cli/programme/hold.rs`.
- [ ] the two exits in `crates/greenlift/src/cli/programme/launch.rs` as above.
- [ ] `--session` kept in the `release` lock-timeout retry in `crates/greenlift/src/cli/programme/session.rs`, with a test that holds the lock and reads the printed `next:` line.
- [ ] tests in `crates/greenlift/tests/programme_launch.rs`:
  - a signal during the held fast-forward, with the claim store's lock held
    by the test across the release: exit 143, the warning and the kept-record
    line are said, one launch record remains naming the new session, and the
    claim is still held by that session (`a_failed_release_at_a_signal_keeps_the_record`). After the lock is let go, `greenlift programme launches` lists the session and one drive pass releases the claim.
  - `a_failed_release_at_a_failed_spawn_keeps_the_record`: the launcher cannot spawn and the lock is held across the release: the kept-record line and the release command are said, and the record remains.
  - the existing `a_signal_in_a_held_local_step_is_said_at_once_and_releases_the_claim`
    still passes (record deleted on a good release).
- [ ] a release note fragment, `changes/failed-release-keeps-launch-record.md`.

## Verification

| Check | Input | Expected |
|---|---|---|
| new tests | `cargo test -p greenlift --test programme_launch a_failed_release` | 2 tests run and pass: record kept, line said at both exits, drive pass releases the claim |
| old signal tests | `cargo test -p greenlift --test programme_launch signal` | pass unchanged |
| hold unit tests | `cargo test -p greenlift --bin greenlift hold` | pass |
| piloted | the new test drives the real binary on a fixture repository | stderr shows the kept-record line and `next: greenlift programme release` |

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=d2a5cceb8c21 -->
