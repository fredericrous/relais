---
status: done
branch: prog/fleet-orchestrator/cosmic-cart-ctrl-c-during-launch-catch-up-gives-no-hint
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/cosmic-cart-ctrl-c-during-launch-catch-up-gives-no-hint
plan-id: p-01MB4S42NRAA4DB0VAYYZ76KT6
---
# Ctrl-C during a launch's catch-up

## Review panel

👉 **Decide:** none — approve if a second Ctrl-C that waits for the git step beats one that leaves it.
**Changed by review:** no git step is left running; a release outwaits a busy lock; a closed stderr never skips it.
📍 relais · 1 phase · 1 release note · 981 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex (gpt-6-astra).
**Verdicts:** 2 rounds, all approve-with-changes; codex approve-with-changes, its high fixed; mediums carried into implementation.
📄 Full reviews: [reviews](2026-12-31-ctrl-c-during-launch-catch-up.reviews.md)

## Picture

```
 claim: driver -> session      catch-up's git steps       session starts
 ---|--------------------------|--------------------------|---------
    |<------------- signals deferred ------------------->| usual effect
                               |
 1st ^C  hint printed at once; the git step ends; claim released, exit 130
 2nd ^C  recorded, nothing cut: the same end
```

From the claim's move until the session starts, no Ctrl-C leaves it held by
a session that never ran.

## Goal

A person who types Ctrl-C while `greenlift programme launch` catches up the
ticket's branches is told at once that it stops after the current step. A
second Ctrl-C no longer kills the launch with the ticket's claim held: the
launch always releases it.

## Finding

`catch_up_branches` in `crates/greenlift/src/cli/programme/launch.rs` defers
SIGINT and SIGTERM. The first is only recorded, and a local git step may last
60 s (`LOCAL_LIMIT`), with nothing said. The second one takes the re-raise
branch of `interrupt::defer`'s handler, since no `interrupt::reading()` guard
is alive during a local step: the process dies with the claim held by a
session that never ran. The same happens on a second signal during the
release itself, and on a first signal between the claim's move (`hand_over`)
and the deferral, a window that holds a call to greenbelay
(`release_drivers_record`).

## Non-goals

- Ending a local git step early, by a kill or by leaving it: it may be
  writing, and each git command has its 60 s limit. A read of origin still
  ends at the first signal, and is killed at once by the second.
- The signals before the claim moves (the driver keeps its claim, and the
  launch says how to go on) and once the session is started.
- `interrupt::defer`'s behaviour for its other callers.
- A claim lock whose holder is stuck: the release still gives up after 2 s
  and warns.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- `launch` defers both signals just before it writes the launch record and
  moves the claim, and holds an `interrupt::reading()` guard with it. Both
  last until the session is started, so a repeat of the signal is recorded and
  never kills the process. A deferral that fails is an
  operational error before anything moved.
- A watcher thread, started with the deferral and ended with it, prints once,
  on the first signal, on stderr, even while the launch is blocked in a git
  step or in greenbelay:

  ```
  greenlift: catch-up: stopping after this step, then releasing any claim taken
  greenlift: catch-up: another Ctrl-C is not needed
  ```

- No move of a branch is begun and no further repository is caught up once a
  signal is pending; a set-aside under way is finished.
- Just before it starts the session the launch reads `pending()`, with the
  deferral still in force. With a signal pending it releases the claim, removes
  the launch record, prints
  `<id> not launched: interrupted; no session was started; claim released`
  and the `next:` line, and exits 130 or 143. The hand-over's own refusal with a signal
  pending is said as today and exits 130 or 143 too; its failure keeps its
  error and exit code.
- The usual effect comes back only once the session is started and its record
  written: from there the claim is the session's and there is nothing to
  release, so no clean-up ever runs with the default handlers. A signal that
  came while the session was being started ends a waiting launch with 130 or
  143 and one line saying that the session runs on, then a `next:` line with
  the `programme launches` command; a `--detach` launch
  prints its `started` line and exits 0, as it is over anyway. A session that
  could not be started has its claim released under the deferral.
- A release (`release_core`) waits for a busy claim lock as if no signal were
  pending: `Store::lock` gives such a wait up after 2 s once one is, and the
  claim would stay held. This holds for every caller of the release.
- From the deferral to the release, the launch's own stderr lines ignore a
  write error: with `2>&1 | tee log` the same Ctrl-C ends `tee`, and
  `eprintln!` would panic before the release.
- The two hint lines carry the catch-up prefix, so the drive does not take one
  as the reason of a failed launch; `caught_up` in `drive/start.rs` leaves
  them out of the drive's report, as it does `reading origin`.

## Phases

- [x] Phase 1: the deferral, the hint and the release, with their tests:
  `crates/greenlift/src/cli/programme/launch.rs`,
  `crates/greenlift/src/cli/programme/launch/signals.rs`,
  `crates/greenlift/src/cli/programme/hold.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift-programme/src/programme/launch/catch_up.rs`,
  `crates/greenlift-programme/src/programme/claim/store.rs`,
  `crates/greenlift/tests/programme_launch.rs`,
  `changes/ctrl-c-launch-catch-up.md`

## Verification

Tests in `crates/greenlift/tests/programme_launch.rs`, on the real binary. A
`post-merge` hook that waits for a file (30 s at most) holds the local
fast-forward step. SIGTERM is sent, since a background run inherits SIGINT
ignored.

| check | expected |
|---|---|
| one signal while the hook holds the step | the hint is on stderr while the step is held; once let go, exit 143, no claim, no launch record, no session |
| a second signal, sent once the hint is read | the launch still runs 1 s later; once the hook is let go, the same end |
| one signal while greenbelay holds `release_drivers_record` | the hint is on stderr while it is held; then exit 143, no claim, no session, branch untouched |
| one signal, then a claim lock kept busy for 4 s by other writers | exit 143, no claim |
| one signal with the reader of stderr already closed | exit 143, no claim |
| one signal while the launcher program is being started | the claim is the session's, or no claim and no session |
| each of these tests but the last on the code before the change | red |
| the drive's `caught_up` over the hint lines | none is relayed; `why_failed` skips them |

Then `cargo test -p greenlift --test programme_launch` and the
`greenlift-programme` catch-up and claim tests pass.

## Decision log

- 2026-12-31: a second signal waits for the git step instead of leaving it:
  a step left behind loses its output pipes and may move the branch after the
  claim is free. decided-by: agent (ADR-0080). This is a chosen exception to
  `cli.signals.ctrl-c-exits` (a second Ctrl-C skips the clean-up): the clean-up
  is bounded (60 s a git command, 20 s for a busy lock), and the first signal
  says a repeat is not needed.
- 2026-12-31: a set-aside under way is finished after a signal, against
  Codex's second finding: stopped between its commands, it leaves a worktree
  detached that the retry never names. decided-by: agent (ADR-0080)
- 2026-12-31: relais run-663e38b91f4b6-ec62 ended `budget_exhausted` (its
  2700 s of verification ran out in the plugin tests), so it accepted nothing.
  Its candidate is the code commit, with the closed-stderr test tightened, one
  test string tidied and the plans warning silenced after a signal.
- 2026-12-31: the low findings on the rebased tree are kept as deliberate. A
  watcher that cannot start leaves the handlers installed: the launch exits at
  once and nothing moved. `started` does not end the watcher: its one caller
  ran `last_read`. `STOPPING` and `REPEAT` sit beside `PREFIX` and `READING`,
  which the drive filters with them. A failed test leaves its launch for 30 s
  at most, the hook's own limit. The hint does not name the 60 s limit, to stay
  in 80 columns. decided-by: agent (ADR-0080)
- 2026-12-31: asked by the review, checked in the source: a terminal Ctrl-C
  does not reach a started session, which `own_session` gives its own.

## Observed

The session's own checks on macOS, not the relais run's, on the tree rebased
onto 5f27bcf449 with the review fixes:

| check | observed |
|---|---|
| one signal in a held step | hint read while the hook held; exit 143, no claim, record or session |
| a second signal | launch alive 1 s later; same end |
| one signal while greenbelay is held | hint read with greenbelay alive; exit 143, branch untouched |
| a claim lock kept busy | the release said it waits, then exit 143, no claim |
| stderr closed, greenbelay failing | exit 143, no claim |
| one signal in a held set-aside | the set-aside finished: branch at origin's tip, old tip kept, files there; exit 143 |
| one signal while the session starts | the session holds the claim |
| the drive over the hint lines | neither relayed nor taken as the reason |
| on the old sources | 6 of the 7 new subprocess tests fail; the session-start one passes, as planned |

- `programme_launch` whole: 52 passed; its signal tests 10 runs of 10. Clippy on
  the workspace: exit 0. Claim, catch-up, launch and hold unit tests pass.
- At a pseudo-terminal, two typed `^C` 1 s apart while a hook held the merge:
  the hint came at once, exit 130, no session, the ticket claimable again.
- Rebased onto c1c317f371, same patch: the workspace suite passes in the
  foreground, as do `make lint-windows`, clippy and fmt. A first run started
  with `nohup … &` failed three SIGINT tests in `tests/it`: such a shell starts
  its children with SIGINT ignored. The three fail again that way and pass in
  the foreground.
- Rebased again onto main (`drive/start.rs` moved): `programme_launch`,
  `programme_claims`, `programme_drive` and the `programme::` unit tests pass.
- Not run: Linux; CI runs it on main.

## Implementation review

- implementation-review: approve-with-changes, then on the delta; every finding fixed (138k, 100 s; delta 82k, 40 s).
- backend: approve-with-changes twice; half-done set-aside fixed (116k, 173 s; delta 59k, 59 s).
- lang:rust, unix: approve on the delta. On the rebased tree e59b60d5: approve-with-changes (89k, 78 s) and approve (96k, 102 s), low findings only.
- tui: approve-with-changes twice; lines cut to 80 columns (63k, 51 s; delta 32k, 24 s).
- deliberate: a failed release still deletes the record, as before; in the ticket's leftovers. The rebased tree's five low findings: Decision log.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=88ac2cae1ef7 -->
