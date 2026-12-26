---
status: done
branch: prog/follow-ups/lyric-shore-the-full-laptop-cluster-seats-test-panics-once-i
repos: [relais]
adrs: []
ticket: relais:follow-ups/lyric-shore-the-full-laptop-cluster-seats-test-panics-once-i
plan-id: p-01MAQSMBBXBCT3YCAB9PS8KFRX
---
# Take test leases while no child starts

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase · done. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** the stop guard comes before the threads; the panics explain themselves; the test's time is measured.
**Verdicts:** 4 approve after round 2, codex approve-with-changes (both applied); 0 carried; words 518 → 690 (×1.33, measurements and codex's high finding).
📄 Full reviews: [reviews](2026-12-26-lease-without-forked-lock-copies.reviews.md)

## Picture

```
now     test A: poll 1 takes admission -- drops it -- poll 2: busy, panics
        test B:          fork [ copy of admission held ] exec
                              ^ the copy outlives poll 1's lock

after   test A: [ write guard: poll 1 ]        [ write guard: poll 2 ]
        test B:                        [ read guard: fork .. exec ]
        no child is forked while a poll holds the lock, so no copy exists
```

Why a second lease finds the queue lock busy, and what the guard changes.

## Goal

`a_full_laptop_leaves_the_cluster_seats_free` stops failing at random. It takes
three leases in a row. Each `Waiter::poll` holds the slots crate's `admission`
flock for a moment, and a sibling test that forks a child then gives the child
a copy, which keeps the lock until the child execs. The next poll finds it busy
and returns the empty `Queue::default()`, the queue in every report.

## Non-goals

- The slots crate: a non-blocking poll that misses the lock is its contract, and
  production waits poll again (f156).
- `slots_once.rs` and `heavy/tests.rs`: no lease there follows another poll of
  the same directory without a wait of its own.

## Code review

- relais: backend, lang:rust, unix (tui left out: no output change)

## Behaviour

In `crates/relais/tests/programme_capacity.rs`:

1. A static `RwLock` is held for reading while a child starts and for writing
   while `lease_in` joins the queue and polls. `spawn` returns once the child
   has exec'd, so children still start and run in parallel.
2. Every child of the file starts through one helper, `start`; `output` runs
   one to its end with it. No `.output()`, `.status()` or other `.spawn()` of a
   command is left in the file; this is a convention no check enforces. A failed
   spawn panics at the caller, with the program and the error.
3. `lease_in` still polls once and still panics on `Waiting`: no retry. The
   message says that `waiting: 0` means a busy admission lock, and names the guard.
4. A new test takes three leases in a row in 20 directories while four threads
   start children. It goes red when the guard in `start` is removed. Its stop
   flag is armed before the first thread, so a panic there ends the test.

## Phases

- [x] Phase 1 — the guard, the helpers, the test, and the ticket's Resolution:
  `crates/relais/tests/programme_capacity.rs`,
  `docs/programmes/follow-ups/lyric-shore-the-full-laptop-cluster-seats-test-panics-once-i.md`

No release note: only a test changes.

## Verification

Load: 6 burners, the whole test binary, 4 runs at a time. The last row ran under
`scripts/under-load.sh 6` and is judged by exit status; the rows above it used
six `yes` processes, before the repository's rule was seen.

| Check | Expected | Observed |
| --- | --- | --- |
| before: 50 runs under load | red | 6 of 50 red, all this test, `Queue { position: 0, waiting: 0, holders: [], unknown: 0, reason: None }` |
| the new test with the guard in `start` removed | red | red 20 of 20 idle and 20 of 20 under load, the same empty queue |
| the new test's own time | a few seconds | 0.9 to 3 s idle, 3 s at most under load |
| search the file for `.output()`, `.status()`, `.spawn()` of a command | one hit, in `start` | one hit, in `start` |
| a panic injected after the threads start | the test ends, red | red in 0.14 s |
| after: 50 runs in a row under load | 50 green | 50 exits of 0, 29 passed each, 21 s at most |

## Rollback

Revert the commit; only a test file changes.

## Decision log

- 2026-12-26: a guard over a retry loop (`once_unlocked` in `cli/slots/mod.rs`),
  because the ticket asks for the race to go, and a loop would hide a real miss.
- 2026-12-26: 20 rounds in the new test, not 100: as red without the guard, and
  a quarter of the time.
- 2026-12-26: written by hand, not by a relais run: one helper in one test file.

## Outcome

The cause was the lock miss the ticket named first, not host state: no slot was
full. The file's tests now start children and take leases in turn. All runs here
were on macOS (arm64); CI runs the file on Linux and on Intel macOS.

## Implementation review

- implementation-review: approve-with-changes twice; its one finding, this plan left open, is fixed by this commit (88k + 44k tokens, 51 s + 44 s).
- lang:rust: approve on the Delta; an assertion that could not fail is removed, 50 of 50 runs green again (49k + 13k, 77 s + 6 s).
- backend: approve, no finding (70k, 93 s).
- unix: approve, no finding (44k, 23 s).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=0009fcaeaaff -->
