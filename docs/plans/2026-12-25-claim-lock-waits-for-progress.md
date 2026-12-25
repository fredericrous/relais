---
status: done
branch: prog/follow-ups/genial-kite-the-twenty-parallel-claims-test-is-flaky-under-l
repos: [relais]
adrs: []
ticket: relais:follow-ups/genial-kite-the-twenty-parallel-claims-test-is-flaky-under-l
plan-id: p-01MAPRW36NQ7SA16G7S4357CGX
---
# Claim lock waits for progress

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase · shipped in this PR · next: none. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit, not run.
**Changed by review:** both new stderr texts, the forced load defined, a real-directory test of the wait.
**Verdicts:** 4 approve-with-changes; 5 carried into implementation; words 733 → 1000 (×1.36, fixes to unverifiable statements); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-25-claim-lock-waits-for-progress.reviews.md)

## Picture

```
20 claims, one lock per programme

today   [hold: write + 2 disk syncs][hold ...][again, to refresh] ...
        the 20th gives up 2 s after it ASKED

after   [hold: write][hold: write][hold: write] ...   (no second turn to refresh)
        a claimant gives up after 2 watched seconds with no claim WRITTEN or
        DELETED (one look counts 100 ms at most), or 20 s in all
```

One programme's queue of claimants, and what starts the 2 s clock.

## Goal

`twenty_parallel_claims_exit_zero_and_write_one_value` passes on a loaded
host, because claims stop failing there: the hold is real, not a test fake.
Measured on 2026-12-25 with a prototype of this plan:

- A claim write does two `sync_all` under the lock. On macOS that is
  `F_FULLFSYNC`: 57 to 80 ms a claim at the median, against 1.4 ms for a plain
  `fsync`. 20 claims need 1.1 to 1.6 s of the 2 s on a quiet disk.
- After its claim, each command takes the lock again to refresh the claim it
  has just written (30 to 37 holds for 20 claims).
- With 6 threads beside it that each loop a 64 KiB write and `F_FULLFSYNC`
  on the same volume (the forced load), the test
  on main fails 10 runs of 10. Without the syncs it still fails 15 of 50: a
  rename alone then takes up to 0.35 s and one hold up to 1 s, so the queue
  outlasts 2 s although every holder gets its claim written.
- A host that stops every process for 2.5 s also reads as a stuck lock (2 of
  12 rounds with the claimants stopped and resumed).

## Non-goals

- A lock per ticket, or a fair queue: the sweep and the tombstones work on the
  whole programme under one lock.
- The syncs of every other `write_atomic` caller.
- The hook passes' 30 ms wait: it stays a hard limit.

## Code review
- relais: backend, lang:rust, unix (tui left out: two stderr lines, their words fixed here by its plan review)

## Behaviour

1. **No sync under the lock.** Claims are written by a new
   `write_atomic_unsynced`: staged and renamed as before, so a reader or a
   killed writer sees the old claim or the new, without the two `sync_all`.
   The switch inside `fsutil` is an enum named `Durability`, not `Sync`, which
   would shadow the prelude trait.
   After a power cut a claim may be gone, old or empty. Its session died with
   the host; a file that does not parse holds its ticket for one minute; the
   store's deletes were never synced either.
2. **No second turn.** A refresh pass leaves a programme alone, lock not
   taken, when the session's claims there already carry its `now`.
3. **2 s without progress, not 2 s in the queue.** `Store::lock` gives up when
   no claim of the programme was written or deleted for `LOCK_WAIT` (the
   directory's modification time, read at each look), or after 20 s in all. A
   lock that is stuck still fails after 2 s of watched time (item 4; more wall
   time on a stalling host, never past 20 s) with the same line, `stayed held
   for N s`; one that is only busy is waited for. The seconds in the line are the
   ones waited. When the 20 s limit ends a wait in which claims were still
   being written, the line goes on: `stayed held for 20 s (other claims were
   still being written; retry)`. A holder that writes nothing does not count as progress.
   A wait that passes 2 s behind a moving queue prints one line on stderr, once, `relais: waiting for
   the claim lock <path>: other claims are being written`; the hook passes
   never print it.
4. **A stopped host is not a stuck holder.** One look counts at most 100 ms
   toward the 2 s, as neither side ran during a longer gap. The 20 s limit
   stays wall time.

## Phases

- [x] Phase 1 — the write and the wait: `crates/greenlift-core/src/fsutil.rs`,
  `crates/greenlift-programme/src/programme/claim.rs`,
  `crates/greenlift-programme/src/programme/claim/rules.rs`,
  `crates/greenlift-programme/src/programme/claim/store.rs`,
  `crates/greenlift-programme/src/programme/claim/store/slug_lock.rs`,
  `crates/relais/src/cli/ctx.rs`, `changes/claim-lock-progress.md`

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| the test on main, 10 runs under the forced load (6 threads looping a 64 KiB write and `F_FULLFSYNC` on the test's volume, started before the run) | fails each time | 10 of 10 fail (`stayed held for 2 s`) |
| the test, 50 runs in a row under the same load | 50 pass | 50 of 50 on 579d92e0c7 and 50 of 50 on d1790b8f5d (median 20 s a run, longest single wait 13.6 s); the last commit changes how a wait is named, not this path |
| the test on a quiet host | not slower than main's 4.2 to 4.6 s | 2.2 to 2.5 s |
| median claim write under the lock on macOS (no unit test can see a sync come back) | well under the 57 to 80 ms measured with the syncs | 0.7 ms |
| 20 claim processes started, all sent `SIGSTOP` mid-queue and `SIGCONT` 2.5 s later, 30 rounds | 20 exits 0 in every round | 30 of 30 rounds, on the final tree |
| `Patience`: claims unchanged; changing each second; changing once then not; one look 4 s late; hook wait with a change | gives up at 2 s; at 20 s; 2 s after the change; 1.9 s still left; at 30 ms | as expected; an unreadable directory is no change either |
| `Store::lock_within` on a real directory, stall 1 s: a holder writes claims for longer than the stall, then lets go | the waiter gets the lock; the test fails with `last_written` stubbed to `None` | passes with the 2 s stall; fails with the stub. 12 rounds under the forced load: 0 failures |
| a claim at `now`, then `refresh_session_once(session, now)` with that lock held | `done` 0, `skipped` 0 | as expected |
| `a_lock_that_stays_held_exits_1_naming_the_lock_and_the_retry` | passes unchanged | passes, one assertion added: no waiting line |
| a claim command behind a holder that writes until told to stop | exit 0, the waiting line once | as expected |
| a hook pass behind a holder that keeps writing | skipped at its grace | as expected; fails when wired to the 20 s limit |
| a pending signal during a wait for a busy lock | the wait ends after the stall, named interrupted | as expected with the signal injected; no real Ctrl-C was sent |

## Decision log

- 2026-12-25 — the longer wait is never the whole fix: a stuck lock still
  fails after 2 watched seconds, and a queue is waited for only while claims get written.
- 2026-12-25 — the change was prototyped and measured before this plan, as the
  first two causes alone did not make the test pass.
- 2026-12-25 — added in review: a wait that outlasted 2 s ends once a deferred
  Ctrl-C or SIGTERM is pending, with `(the wait was interrupted)`. Without it,
  `drive` and `tick` would take up to 20 s to answer one.
- 2026-12-25 — the 20 s stay under the 60 s others wait for `starts.lock`,
  which a launch holds while it claims.

## Implementation review

- implementation-review (opus): approve-with-changes, 3 rounds, 219k tokens, 200 s; 8 fixed. deliberate, after the confirming Delta: the signal test asserts no duration; the drive's signal rule keeps "a claim under way finishes first", as one still waiting for the lock has not begun.
- backend (sonnet): approve; 6 findings fixed; 159k, 142 s.
- lang:rust (sonnet): approve; 5 findings fixed; 134k, 100 s.
- unix (sonnet): approve; 1 finding fixed; 113k, 95 s.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=cc93abad9bf7 -->
