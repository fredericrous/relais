---
status: done
branch: prog/follow-ups/cool-heron-a-driver-clear-test-times-out-waiting-for-t2-to
repos: [relais]
adrs: []
ticket: relais:follow-ups/cool-heron-a-driver-clear-test-times-out-waiting-for-t2-to
plan-id: p-01MAPMX8CM558FZKSTR0FDDH0P
---
# A hand launch waits for its repository

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase, done. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** pause and closure re-read after the wait; clone time not counted; a `next:` line; signal tests.
**Verdicts:** 2 approve, 2 approve-with-changes; 2 carried into implementation; words 795 → 1019 (×1.28, all fixes of findings); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-25-launch-waits-for-repository.reviews.md)

## Picture

```
now     launch t1  [lock alpha .... claim moves] session t1 starts
        launch t2  try lock alpha: held -> exit 1, "try again shortly"
        the test   waits 60 s for t2.started, then "timed out"

after   launch t1  [lock alpha .... claim moves] session t1 starts
        launch t2  wait (up to 60 s) ...... [lock alpha ...] t2 starts
        the test   a launcher that exits early fails it, with its stderr
```

Two hand launches on one repository at the same moment: why the second one
starts nothing today, and what it does after.

## Goal

`a_driver_clears_with_three_running_and_the_next_one_adopts_them` stops timing
out at `waiting for t2 to start`. The cause is in the product, not in the
test: `relais programme launch` takes `orchestrator/repo-<key>.lock` with one
try (`Cloner::bring_back`) and, when a concurrent launch on the same repository
holds it, starts nothing and exits 1. The lock came with t71 (`157863c657`). The
test starts three launches at once and reads no launcher's output, so a refused
one looks like a slow one.

Reproduced before this plan: with the lock held by another process, `launch t2`
exits 1 every time and `t2.started` never appears; with nothing forced, 31 of
180 launches were refused over 60 worlds, 8 at a time.

## Non-goals

- The drive: it still tries once and skips the ticket until its next pass.
- `relais programme repos clone`: still one try.
- The claim lock's 2 s bound (`LOCK_WAIT`). It timed out only with 24 worlds
  at a time on this 12-core host. Verification counts it apart.
- A longer timeout in the test.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

1. `launch` (`Asker::Person`), and so `relaunch`, waits for each repository lock
   it needs, polling every 50 ms, for at most 60 s of waiting over all of them;
   time spent cloning does not count. It says so once per repository it waits
   on, on stderr, with the time left:
   `relais: alpha is in use by a removal or another start; waiting up to 60 s`.
2. When the wait ends with the lock still held, the launch ends as today: the
   `t2 not launched: alpha is in use …; try again shortly` line, exit 1, nothing
   claimed, and now a `next:` line with the launch as given
   (`retry_as_given`). A launch keeps its repository locks while it waits for
   `starts.lock`, so a second one can end this way behind a healthy one, and one
   launch can wait up to 60 s for each of the two.
3. `SIGINT` and `SIGTERM` end the wait at once, with an
   `interrupted; no session was started` line, the retry, how to give the ticket
   back, and the existing exit status. The wait is a helper
   in `repos.rs` that takes the time left and a notice callback. It only reads
   `interrupt::pending()`; `hold_repositories` owns the deferral, around the
   clone too.
4. What was read before the wait is not trusted after it. The kill switch is
   read again on every path, not only when a host place is asked for, and `now`
   is read again before the driver's claim is checked. A launch that waited also
   reads the programme again: a pause set meanwhile refuses as `refuse_paused`
   does, a map approved meanwhile is the tick's and refuses as it does before the
   wait, the driver's claim released, and a ticket closed meanwhile is refused
   as not open.
5. No deadlock. Every launch locks repositories in sorted order and takes
   `starts.lock` after them; `relaunch` lets `starts.lock` go before it
   launches; the drive holds `starts.lock` and only tries a repository. Every
   wait has its bound.
6. The test's start waits watch the launcher too: one that exits before its
   session started fails the test at once, with its exit status and stderr. A
   start wait that times out stops the launchers and prints their stderr too.

## Phases

- [x] Phase 1 — the wait, its tests and the note:
  `crates/relais/src/cli/programme/repos.rs`,
  `crates/relais/src/cli/programme/launch.rs`,
  `crates/relais/src/cli/mod.rs` (the `launch` and `relaunch` help: both
  waits, at most 120 s of waiting, clone time not counted),
  `crates/relais/tests/programme_repos.rs`,
  `crates/relais/tests/programme_clear.rs`,
  `changes/launch-waits-for-repository.md`; then the ticket's Resolution.

## Tests

- `programme_repos.rs`: a hand launch started while the test holds the lock
  prints the waiting line once; the test lets go after reading it; the launch
  exits 0 and its session ran. Red before the fix, every time.
- `repos.rs` unit: a lock held past a short wait answers `InUse` and says so
  once; the drive's asker answers at once and says nothing.
- `programme_repos.rs`, each launch started with the lock held and acted on
  after its waiting line: `SIGINT`, then `SIGTERM`, exits 130 and 143 with no
  session; a kill switch, a pause and a ticket close, each set before the lock
  is let go, start no session.

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| before: `launch t2` with the lock held elsewhere, 3 times | exit 1, t2 never starts | exit 1, 3 of 3 |
| before: 60 worlds, 8 at a time, 3 launches each | refusals | 31 of 180 |
| the new integration test without the fix | red | before the rebase: red with the wait set to zero, and the `relaunch` kill-switch test red with its re-read off. On the rebased tree, 2026-12-26: all 8 `wait` tests red with the wait set to zero; with the programme not read again, the pause, approval, close and paused cluster tests |
| `launch --cluster` with the lock held, then let go | the actor starts, recorded `cluster`; paused meanwhile, nothing starts | as expected: exit 0 and `"cluster": true`; exit 8, no session |
| the rebased tree, 2026-12-26 | the launch, relaunch and repository tests pass, and the clear test | 40, 19 and 33 pass; the clear file's 14 pass, then the clear test 3 times more, 6.9 to 10.5 s; the load figures above are from before the rebase |
| the same 60 worlds, 8 at a time, after | none refused | 0 of 180 refused |
| 24 worlds at a time, after | no repository refusal; claim-lock timeouts counted | no repository refusal; 16 of 180 ended on the claim lock's 2 s bound |
| the clear test 200 times in a row beside a CPU load | 200 pass; time per run no worse than before (7.3 to 8.6 s) | 222 of 222 passed beside a CPU load, host load 18 to 50 at the end of each batch, at most 25.4 s; interleaved on a calmer host: 9.7 s before, 10.1 s after, means of 8 runs each; then 36 of 36 on the test as reviewed, host load 52 |
| longest launch over the 60 worlds, 8 at a time | well under 60 s | 7.1 s for a world's three claims and launches together |
| SIGINT and SIGTERM during the wait | exit 130 and 143 at once, nothing claimed | 130 and 143, `no session was started`, the retry and the release line, with the lock still held; 143 and the same lines in the wait for `starts.lock` |
| kill switch, pause or ticket close during the wait | each refuses, no session starts | exit 3, 8 and 2, no session, no launch record; a pause during the `starts.lock` wait: exit 8, the same |
| a `relaunch` whose launch ends on a held claim lock | one `next:` line, naming `relaunch`; no session | as expected; red when `relaunch` passes no retry |

## Rollback

Revert the commit: a launch tries once again.

## Decision log

- 2026-12-25: wait in `launch` over starting the test's launches one after the
  other, because a driver that starts three tickets at once meets the same
  refusal. decided-by: agent (ADR-0080).
- 2026-12-25: wait over a shared lock for launches, because the holder may also
  clone, which must stay exclusive.
- 2026-12-25: the relais run `run-6637507133ebb-12149` wrote the candidate and
  ended `budget_exhausted` after queueing for host slots; its one failure was
  `a_queue_does_not_spend_the_work_budget`, a known flake (follow-ups
  `smart-belfry`). The candidate was applied by hand and checked here.
- 2026-12-25: the start wait also waits for the session's pid in the launch
  record, because a launcher killed between the spawn and that write leaves a
  session with no pid, the next race in the same test.
- 2026-12-25: the implementation review widened two behaviours, in
  `host_place.rs` and `relaunch.rs`: the programme is read again after a wait
  for a host place too, and a `relaunch` that ends on a held repository prints
  its own retry, since the claim it took goes back.
- 2026-12-26: rebased over the launch into a cluster actor (#1416). A cluster
  launch reads the same checkout, so it waits for the repository and is read
  again after the wait; it asks for a seat with no wait and never for a host
  place. One test covers it. decided-by: agent (ADR-0080).
- 2026-12-26: the wait tests start the command with SIGINT and SIGTERM at their
  default, because a run in the background inherits SIGINT ignored, and there
  the signal test failed every time.
- 2026-12-26: the review of the rebased tree added three behaviours. An approval
  during a wait hands the map to the tick, so the launch is refused as it is
  before the wait and gives the driver's claim back. A launch that ends on a
  held repository or a signal also says how to give the ticket back, since the
  driver still holds it. The interrupt
  line says `no session was started`, not `nothing was claimed`, which read as if
  the ticket were free. decided-by: agent (ADR-0080).

## Outcome

Two hand launches on one repository no longer refuse each other, and a clear
test whose launcher ends early says why at once.

## Implementation review

- Before the rebase, 2026-12-25: five seats, two blocking and five other findings fixed, approve.
- Rebased tree, 2026-12-26, implementation-review: approve on the confirming Delta; the stale signal row and the silent host-place wait fixed (125k + 66k + 77k tokens).
- backend, lang:rust, unix: approve on the confirming Delta; approval read again, claim released, exhaustive `may_free_soon` (94k, 90k, 80k in round 1).
- tui: approve-with-changes, two low. deliberate: `relaunch`'s own host-place wait predates this plan, filed; the release line stays before the refusal, as style.
- deliberate: `retry` stays an `Option`; its doc comment says what absence means.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=2f2661da913a -->
