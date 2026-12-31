---
status: done
branch: prog/follow-ups/heavy-denim-repair-red-main-test-ubuntu-latest-since-7b25daa
repos: [relais]
ticket: relais:follow-ups/heavy-denim-repair-red-main-test-ubuntu-latest-since-7b25daa
plan-id: p-01MB52DW33XAM5A8TE4S929N88
---
# The newest launch is the newest within one second

## Review panel

👉 **Decide:** none; a ticket agent runs it (programme approval).
📍 relais · 3 phases · 1 merge candidate · 895 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6). Codex (high).
**Changed by review:** a test on the record a real launch writes; opposite ids for `in_flight`; a red baseline for the Linux loops.
**Verdicts:** 4 approve; 0 carried; words 729 → 895 (×1.23). Codex: 2 carried.

## Picture

```
t3 launched twice in one second (launched_at = 100 for both)

  today   sort by (ticket, launched_at, session id)
          [ 100 0a1b.. second ] [ 100 f3c2.. FIRST ]  <- read as newest
          the pass salvages the first again -> "skipped t3: is held by
          0a1b", takes t5 instead, and never judges the second's hold

  after   sort by (ticket, launched_at, launched_at_ms, session id)
          [ 100 .120 first ] [ 100 .870 SECOND ]      <- the newest
```

A ticket restarted within the second of its last launch keeps its order.

## Goal

`test (ubuntu-latest)` is red on most main runs since 7b25daa7f, from two causes:

1. **A drive bug.** Four of the six failing runs read (52876815987, 52887543773,
   52890481938, 52891400086) fail in
   `a_spent_run_restarts_on_its_branch_ahead_of_the_factory_and_is_judged_when_held_again`.
   A launch record dates its launch in whole seconds, and equal seconds are ordered
   by session id, which is random. When a restarted ticket launches in the second
   of its first launch, the older launch may read as the newest. Reproduced on
   macOS: with `launched_at` rounded down so that both launches share a second,
   the test failed 9 of 10 runs with CI's own output.
2. **A test race.** The other two (52883658109, 52888897233) fail in `ci_gh`'s
   tests with "gh could not start: Text file busy": the tests write a `gh` shim
   and exec it while a sibling test's forked child still holds its write handle.

## Non-goals

- No change to `launched_at`, to the fields `launches --json` prints, or to `RECORD_VERSION`.
  Only which launch counts as a ticket's newest changes, when two share a second.
- No change to `EventStore::covers`, which compares a release's second on purpose.
- Scripts that other test binaries write and exec unprimed: not seen failing; the
  report lists them as a leftover.

## Code review

- relais: backend, lang:rust, unix (tui left out: no output change)

## Behaviour

- `LaunchRecord` gains `launched_at_ms: Option<i64>` (unix milliseconds, optional
  in the file, absent on a record of an older greenlift).
- `LaunchRecord::launch_order()` returns `(launched_at, launched_at_ms, session)`.
  A record without the milliseconds sorts before one with them in the same second:
  the older greenlift wrote it first. Every reader that picks a ticket's newest
  launch uses it: `read_matching`'s sort (so `launches`, `wait`, `stranded`, the
  drive, the earlier report), `worktree_budget::in_flight` and herdr's reap.
- `programme launch` reads the clock once for both fields, so they always agree,
  and its second write of the record (with the pid) keeps the same time.
- `test_support::shell_script(path, body)` writes an executable `/bin/sh` script
  that exits at once when its first argument is `prime`, then primes it, so the
  caller's exec is never refused as busy and the body does not run early.

## Phases

- [x] Phase 1 — the order: `crates/greenlift-programme/src/programme/launch/record.rs`,
  `crates/greenlift-programme/src/programme/worktree_budget.rs`,
  `crates/greenlift-programme/src/programme/herdr/reap.rs`,
  `crates/greenlift/src/cli/programme/launch.rs`; every test that builds a
  `LaunchRecord` literal gets the new field. Unit tests, red first: two records of one ticket in one
  second, through `read_programme` and herdr's reap with the older holding the greater
  session id, and through `in_flight` with the older holding the smaller one (it keeps the
  first of equal seconds, so the other ids pass today); a record with no milliseconds
  sorts first. A test of `programme launch` reads the record left on disk after the pid
  write: `launched_at_ms` is set and `launched_at_ms.div_euclid(1000) == launched_at`.
- [x] Phase 2 — the tests: `shell_script` in
  `crates/greenlift-core/src/test_support.rs`, used by the `gh` shims of
  `crates/greenlift/src/cli/programme/ci_gh.rs`,
  `crates/greenlift/src/cli/programme/waits.rs`,
  `crates/greenlift/src/cli/programme/drive/main_red.rs`,
  `crates/greenlift/src/cli/programme/drive/main_red/read_tests.rs` and the herdr
  fakes of `crates/greenlift/src/cli/programme/launch.rs`, all in the test binary
  that failed; a Linux-only test opens a write handle on
  the script's path before the call, releases it from another thread 200 ms after the
  script landed (well inside the 10 s busy retry), and asserts that the next exec
  succeeds; a unix test makes a script whose body creates a marker file and finds none.
  In `crates/greenlift/tests/programme_drive.rs` the fake `claude` is primed, and
  `wait_for_results` counts only exit files with text: the launcher creates them
  empty, so today it waits for nothing. Its bound now takes effect, so it goes from 20 s
  to 60 s, the bound of the fake's own waits.
- [x] Phase 3 — `changes/newest-launch-within-one-second.md`.

## Verification

| Check | Expected |
|---|---|
| The three order tests without the new key | red; green with it |
| The salvage test, `launched_at` rounded down (mutation, not committed), 10 runs | 9 of 10 red before; 10 of 10 green after |
| `cargo test -p greenlift --test programme_drive` | green |
| `cargo test -p greenlift --bin greenlift` and `-p greenlift-programme` | green |
| The held-handle test in a Linux container (podman), priming removed (mutation, not committed), then restored | "Text file busy" without; green with |
| In the same container under load: the `ci_gh` tests, 200 runs on the base and on the branch; the salvage test, 50 runs on the branch | base: the busy count is recorded (0 proves nothing about the race); branch: no failure |

## Decision log

- 2026-12-31: milliseconds in a new optional field, not a finer `launched_at`: an
  older greenlift reads the seconds, and the board and `--json` print them.
- 2026-12-31: not the record file's mtime: the launcher rewrites the file with the
  pid and each heartbeat.

- 2026-12-31: `wait_for_results` counting only written statuses landed first, in #1796 (ticket
  acid-bugle), with the same symptom as cause 1. The rebase keeps #1796's version; from
  Phase 2 only the 60 s bound remains here, the bound of the fake's own waits.
- 2026-12-31: the hold is judged: land. The held run, run-663e5bfb8e249-3568, stopped on its
  wall time with no failed check. The relaunched session ran the checks on the rebased code by
  hand and had it reviewed again; the run itself stays `budget_exhausted`, not accepted.

## Beyond the plan

- Every fake that `programme_drive.rs` execs goes through `shell_script`, not only `claude`.
- `ci_gh`'s `no_child_starts_after_a_signal_...` waits for the log's line: it failed twice in
  the base's 200 Linux runs.

## Results

On the final code unless a line says otherwise; macOS unless said; Linux is podman's `rust`
image, as root.

- Order tests, red: `launch_order` without the milliseconds fails the `read_programme` and
  herdr tests; `in_flight` with its old comparison fails its own. All green with the fix.
- Salvage test with `launched_at` rounded down: 9 of 10 red before the fix, 10 of 10 green
  after, on the first version. On the final code, rebased onto #1796, with both launches in one
  second: 6 of 10 red with the milliseconds left out of `launch_order`, 0 of 10 with them. So
  #1796 alone does not fix cause 1.
- After the rebase, macOS: `greenlift-core` 238, `greenlift-programme` 992, `--bin greenlift`
  795, `programme_drive` 126, `programme_launch` 52, all green. The Linux loops were not run again.
- `greenlift-programme` lib 992, `--bin greenlift` 795, `programme_launch` 52,
  `programme_capacity` 30, `greenlift-core` lib, `programme_watch` and `slots_once`: green.
- `programme_drive` on Linux with 4 busy loops: 126 of 126, five runs in a row. The slowest
  `wait_for_results` took 125 ms, so 60 s is far above twice the measured maximum.
- Held-handle test on Linux: "Text file busy" without the priming, green with it.
- `ci_gh` tests on Linux under load, 200 runs each: base 8 failed (6 "Text file busy"; the
  other 2 are `no_child_starts_after_a_signal_...`, fixed here: it now waits for the log's
  line), branch 0 (before the rebase).
- Salvage test on Linux under load, unmutated: 0 of 50 failed (before the rebase).
- `programme_capacity` on Linux as root: 2 of 30 fail, both by `chmod 000`, which root
  ignores; the suite is green on macOS, and the CI runner is not root.

## Implementation review

- Round 1, implementation-review: approve-with-changes (127k, 74 s): measure the bound, run the reds, rerun after the rebase. Delta: approve-with-changes (77k, 41 s), plan wording, corrected.
- backend: approve-with-changes (91k, 76 s): every fake of `programme_drive` primed, bound measured. Delta (33k, 45 s): a `start` test with a fixed time, deliberate: low, the single `DateTime` covers it; a leftover.
- lang:rust: approve-with-changes (65k, 37 s): `record` and `start` take a `DateTime<Utc>`. unix: approve (68k, 29 s). Deltas: both approve.
- After the rebase, round 1: implementation-review approve-with-changes (133k, 66 s): plan text only, corrected. backend approve (93k, 68 s), unix approve (57k, 24 s), lang:rust approve (81k, 44 s): `launch_order` stays `pub`, deliberate: like the record's other methods.

## Full reviews (reference)

Round 1: backend approve-with-changes (78k, 138 s): a test on the record a launch leaves;
the held handle released from a second thread; counts for the Linux loops; size the wait
bound. lang:rust approve-with-changes (66k, 73 s): opposite ids for `in_flight`; the
writer's test; the body does not run early. tui approve (35k, 25 s): the non-goal's
wording. unix approve-with-changes (49k, 53 s): the held handle; a base run of the loop.
All accepted.

Round 2: backend (39k, 62 s), lang:rust (34k, 66 s), tui (16k, 8 s), unix (22k, 19 s):
approve, every finding resolved.

Codex (high): approve-with-changes, 2 medium, carried into implementation: derive the
`wait_for_results` bound from five measured full-suite runs under load; run
`greenlift-core`'s `test_support::tests` on macOS and Linux.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=b0301292ae70 -->
