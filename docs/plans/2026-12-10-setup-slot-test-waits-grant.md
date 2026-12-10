---
status: done
branch: prog/follow-ups/f54-heavy-setup-slot-test-flake
repos: [relais]
adrs: []
ticket: relais:follow-ups/f54-heavy-setup-slot-test-flake
plan-id: p-01M9FSYGVP495K5S0RYADHPRGH
---
# The setup-slot test waits for the grant

## Review panel
👉 **Decide:** none — approve if a 20 ms real wait after the release, with every assertion exact, ends the flake.
📍 relais · 1 phase · next: Phase 1, the test. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit.
**Changed by review:** budget arithmetic stated; harness spelled out with its 1% bound; the budget assert gets a message.
**Verdicts:** round 2 all four approve; 2 carried; words 674 → 813 (×1.21); remove 0, merge 0.
📄 Full reviews: [2026-12-10-setup-slot-test-waits-grant.reviews.md](2026-12-10-setup-slot-test-waits-grant.reviews.md)

## Picture
```
manual clock: 1 s per queue sleep, no real time spent
  sleep 1  2  3 | holder dropped
                | slot flock still held by a sibling's forked child
                | until it execs (the #645 cause), real ms long
  before: polls 4..73 spin instantly, clock 73 s > budget 50 s -> red
  after:  each poll past 3 also waits 20 ms real -> child execs,
          grant comes within a few polls; budget 300 s = stall window
```
The test's queue wait before and after the fix: real time now passes
between polls once the holder is dropped, so the grant is waited for.

## Goal
f54 asks why `setup_keeps_one_slot::a_setup_takes_one_host_slot_for_all_its_steps`
(`crates/greenlift-verify/src/verify/heavy/tests.rs`) flakes under load.
Three failures are on record, and they have one cause:

- 2026-11-27, `other.poll()` not Granted (old `tests.rs:2340`): fixed by
  #645 (`3ceeba7ba`, 2026-11-28, after the v0.93.0 gate). The final poll
  retries for 5 s (`granted_soon`).
- Reproduced today on `origin/main` (523679f81). The `verify::heavy` filter
  was run 8 times, 4 at a time, with 6 `yes` burners. 2 of the 8 runs were
  red at the admission-budget assertion: `left: 49.999s, right: 73s` and
  `right: 62s`. The sleeper advances the manual clock 1 s per queue sleep
  and spends no real time. After the holder is dropped at sleep 3, the slot
  flock can stay held by a sibling thread's forked child until that child
  execs, which is the cause #645 named. The wait polls through that window
  at 1 virtual second per poll. It runs past the 50 s admission budget and
  charges the rest to the total only, so the equality fails. The same spin
  could also run past the 300 s stall window.
- 2026-11-26, `takes == 1` (on #624's code, before #641 rewrote the wait
  onto the greengate loop). `slot_dir` was already per tag and per pid, so
  the journal was never shared between tests. On that code an ended budget
  deferred the take, and the next step took again. That is the same spin
  seen through an older assertion. It cannot be reproduced now because that
  code path is gone.

The test waits for the grant instead of racing it. After the holder is
dropped, each queue sleep also spends 20 ms of real time, so the forked
child has time to exec. The admission budget goes from 50 s to 300 s (the
stall window). That gives the child up to (300 - 3) x 20 ms = 5.9 s of real time to exec, in line with `granted_soon`'s 5 s (#645). At 50 s it had only 47 x 20 ms = 0.94 s. Every assertion stays
as it is.

## Non-goals
- The shared `Advancing` sleeper is unchanged. A dozen sibling tests use it.
- No assertion is loosened. The budget equality, `exhausted() == None`, and
  the one-take and one-release rows all stay exact.
- `host_slots::the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can`
  failed 6 of 8 under the same load (line 1794). It goes to the inbox as a
  follow-up and is not fixed here.

## Code review
- relais: lang:rust (backend unix tui left out: one test's sleeper and budget only)

## Phases
- [x] Phase 1 — `crates/greenlift-verify/src/verify/heavy/tests.rs`: in
  `a_setup_takes_one_host_slot_for_all_its_steps`, a 20 ms real sleep
  after the release, `budgets_on(&clock, 300)`, a doc comment naming
  the cause, and a failure message on the admission-budget `assert_eq!`
  that prints `slept`, names the f54 cause and dumps `{journal}`. Then the ticket's Resolution in
  `docs/programmes/follow-ups/f54-heavy-setup-slot-test-flake.md`. No
  `changes/` fragment, since no user-visible behaviour changes.

## Verification
- The harness: `<binary>` is the lib test executable that
  `cargo test -p greenlift-verify --lib --no-run` prints. Six
  `yes > /dev/null` burners run, and `seq 1 N | xargs -P 4` runs
  `<binary> verify::heavy` N times, one log per run. A red run is counted
  from the `^test ... FAILED` lines, not from an exit code. The script's
  text goes into the ticket's Resolution, so the runs can be repeated.
- Before (baseline): N = 8 on `origin/main`: the target test is red in
  2 of 8 runs (observed).
- After: the same harness with the fix, N = 16: the target test is red in
  0 of 16 runs. If the fix did nothing (p = 2/8), P(0 of 16) = 0.75^16,
  about 1%. `cargo_pins_the_host_slot_for_tests` is red in every direct
  run by design (f48) and is ignored here.
- `cargo test -- verify::heavy::tests::setup_keeps_one_slot` from the
  workspace root: green.
- The pre-commit and push gates: `cargo test --workspace` exits 0 and
  `cargo clippy --all-targets -- -D warnings` exits 0 with no warnings.

## Outcome
Observed (input → expected → actual):
- Baseline, the harness with N = 8 on `origin/main` (523679f81) → red
  sometimes → 2 of 8 red at the admission-budget assertion (`49.999s`
  against `73s` and `62s`).
- After, the harness with N = 16 → 0 red → 0 red and 16 `ok`. The binary
  was built from the first edit (the 20 ms wait and the 300 s budget). The
  later commits change only the assert message, the doc comment and the
  `FLOCK_EXEC_POLL` const (the same 20 ms), so the behaviour is the same.
- `cargo test -p greenlift-verify --lib -- verify::heavy::tests::setup_keeps_one_slot`
  on 294343781 → all ok → exit 0, 8 passed, 0 failed.
- The pre-commit gate on 343afd6ae and 294343781 → 29 checks passed, and
  `cargo test` and `clippy` were deferred because the host was busy. They
  run at the push gate (`amont land`) and on CI.
- The follow-up `host_slots::the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can`
  (red in 6 of 8 before and 8 of 16 after) is in the inbox, line
  aca9ab19, 2026-12-10.

## Implementation review
- implementation-review (opus): r1 approve-with-changes (42k, 34 s). Fixed:
  the `holds-until:` marker and the one `FLOCK_EXEC_POLL` const. The
  Phase tick and Outcome are in this commit. Delta approve-with-changes
  (29k, 25 s), with those two closed here.
- lang:rust (sonnet): r1 approve (40k, 13 s), with no findings.

## Decision log
- 2026-12-10 — the real wait goes in this test's closure, not in
  `Advancing`, because the siblings count sleeps on the manual clock and do
  not race a release.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=d0fbb8e10ca8 -->
