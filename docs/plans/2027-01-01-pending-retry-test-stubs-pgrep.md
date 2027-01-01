---
status: done
branch: prog/follow-ups/stark-trout-repair-red-main-test-macos-15-intel-since-ce6fdd
repos: [relais]
adrs: []
ticket: relais:follow-ups/stark-trout-repair-red-main-test-macos-15-intel-since-ce6fdd
plan-id: p-01MB8A6Z4GWPCV39EHW5JF4HVZ
---
# Pending retry test stubs pgrep

## Review panel

👉 **Decide:** none — approve if a test-only pgrep stub is the right fix.
**Changed by review:** primed stub; a marker assertion; exec pass-through.
📍 relais · 2 phases · 513 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 3 approve, 1 approve-with-changes; 1 carried; words 401 → 513 (×1.28).

## Picture

```
pass reads the seeded pending run (fixed session id)
        |
        v
  pgrep -f <session id>
        |-- no match ----------> never ran --> retried, "event done t1"
        '-- no answer (>2 s,
            error, or a match) -> "running" --> skipped, test red
                ^
                '-- today: the host's pgrep decides
                    after:  the test's own pgrep answers "no match"
```

The picture shows that only a "no match" answer lets the pass retry, and who
gives that answer before and after the change.

## Goal

`test (macos-15-intel)` on main stops failing on
`a_pending_key_with_no_process_is_retried_once`. The test no longer depends
on the host's `pgrep` answering within 2 s for a process that never existed.
The test's own `sh` stub must still answer within that budget.

## Non-goals

- No change to production code. A `pgrep` that gives no answer is read as
  "running" on purpose (`record::session_in_argv`): a running session's claim
  must never be released on a guess. The next pass asks again.
- The other flaky tests seen on that job since (the outage probe, the second
  Ctrl-C, the quiet watch heartbeat).

## Code review
- relais: backend, lang:rust (tui and unix left out: test only, no output change)

## Behaviour

The test puts its own `pgrep` in the world's `bin` directory, which is first
on the `PATH` of the binary under test. It writes it with `World::script`,
which runs it once beforehand, so a first-exec check cannot use up the 2 s
budget. For the seeded session id (`$3`, the call is `-f -- <id>`) it writes a
marker file in `$FAKE_DIR` and exits 1 (no match). It hands every other
question, by `exec` with `"$@"`, to the real `pgrep` found on the test
process's `PATH`. The test keeps its assertions and adds one: the marker
exists after the second pass.

## Evidence

- Run 53015271199 (ce6fdd9a3) and run 53116133311 (5c7fbbf88), job
  `test (macos-15-intel)`: the second pass prints `event ended t2` and
  `event held t3` and no `event done t1`.
- Reproduced locally: a `pgrep` that sleeps 3 s for the seeded id gives the
  same output and the same panic at `programme_drive.rs:555`.
- Inferred, not observed: that CI's `pgrep` gave no answer. The log does not
  say which answer it got.

## Phases

- [x] Phase 1: stub `pgrep` for the seeded session in
  `crates/greenlift/tests/programme_drive.rs`
- [x] Phase 2: write the Resolution and close the ticket in
  `docs/programmes/follow-ups/stark-trout-repair-red-main-test-macos-15-intel-since-ce6fdd.md`

## Decision log

- 2027-01-01: fix the test, not `session_in_argv`, because the cautious
  reading is what protects a live session's claim.
- 2027-01-01: joined the wrapped `## Code review` line, which greenbelay
  could not parse; same profiles.

## Verification

- Phase 1: run the test with an outer `pgrep` that gives no answer for the
  seeded id: red before the change, green after. Observed: a `pgrep`
  sleeping 3 s for that id gave rc 101, no `event done t1`, panic at
  `programme_drive.rs:555`; after the change the same run passed.
- Phase 1: run the test 50 times in a row with one `yes >/dev/null` per
  CPU running: 50 passes. Observed: 12 CPUs, 36 then 14 runs, 50 passes,
  0 failures.
## Implementation review

- implementation-review: approve-with-changes; 3 plan-record findings fixed here (94k, 36 s).
- backend: approve (65k, 42 s).
- lang:rust: approve; deliberate: id typed twice and lossy path display, the marker assertion catches drift (60k, 22 s).

## Outcome

The test stubs `pgrep` for its seeded run. The `test (macos-15-intel)` result
on main is read from CI after the merge and reported on the pull request; a red
on another test goes to a follow-ups ticket.

## Full reviews (reference)

Round 1 (sonnet): backend approve-with-changes, 4 findings (41k, 63 s);
lang:rust approve-with-changes, 3 (41k, 46 s); unix approve-with-changes, 2
(27k, 33 s); tui approve, none (22k, 13 s). All nine accepted.

Round 2: backend approve-with-changes, 1 low (36k, 34 s); lang:rust, unix,
tui approve. The low finding is carried into implementation: a red on another
test after the merge becomes a leftover for a follow-ups ticket, not an edit
of the closed Resolution.

codex: not run (a two-line test change).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=57e8a7c4043c -->
