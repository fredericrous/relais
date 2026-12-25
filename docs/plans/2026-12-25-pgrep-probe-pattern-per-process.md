---
status: done
branch: prog/follow-ups/polite-pebble-programme-watch-tests-collide-under-nextest
repos: [relais]
adrs: []
ticket: relais:follow-ups/polite-pebble-programme-watch-tests-collide-under-nextest
plan-id: p-01MANFKYP6Q829MS89FZRZ37RF
---
# Give each test process its own pgrep probe pattern

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase, done. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** the new test probes first, so threads cannot race it; an impossible decoy pid; a clearer CI failure message.
**Verdicts:** 2 approve, 2 approve-with-changes; 2 carried into implementation; words 528 → 616 (×1.17); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-25-pgrep-probe-pattern-per-process.reviews.md)

## Picture

```
now     test process A > pgrep -f no-process-has-this-9f8e7d  <-- sees --+
        test process B > pgrep -f no-process-has-this-9f8e7d  --- B's ---+
        exit 0, "a process matched", so the test says "no working pgrep"

after   A > pgrep -f no-process-has-this-9f8e7d-101-end
        B > pgrep -f no-process-has-this-9f8e7d-102-end
        neither pattern is in the other's arguments: both exit 1
```

Why two test processes that probe `pgrep` at the same moment fail each other,
and why a pattern per process ends it.

## Goal

The tests of `crates/relais/tests/programme_watch.rs` pass under `cargo
nextest run`, where each test is its own process. The shared resource is the
host's process table: `pgrep_works()` runs `pgrep -f` with one fixed pattern,
and two probes alive together match each other's command line. Its `OnceLock`
prevents that between the threads of one process only. With `CI` set the
probe's wrong answer fails the test; without it the test is skipped and
reads as passed.

## Non-goals

- Moving CI's test step to nextest: a separate decision, as the ticket says.
- The product's own `pgrep -f -- <session>`: it is right to look host-wide.

## Code review

- relais: backend, lang:rust, unix (tui left out: no output change)

## Behaviour

1. The probe's pattern holds the process id and a closing word,
   `no-process-has-this-9f8e7d-<pid>-end`. The closing word matters: `-f`
   matches a substring, and without it pid 10 would match pid 101.
2. `require_pgrep()` asks the probe once per process, so threads under `cargo
   test` do not match each other, and returns the pattern it asked for. When
   `pgrep` does not work it fails the test, with or without `CI`, and says what
   `pgrep` answered. `detached_pid()` fails the same way without perl.
3. A new test takes that pattern from `require_pgrep()`, then holds a live
   decoy, `sh -c 'read _' sh <pattern>` with a piped stdin, killed and waited at
   the end, whose pattern is that of a pid no host can have (this pid followed
   by six zeros). It requires that the decoy's pattern is found and this
   process's is not. It goes red with the fixed pattern, in the probe or in
   `probe_pattern(pid)`, and with a pattern lacking the closing word.
4. Every session id a test puts in a process's arguments comes from
   `session_id(tag)`, which holds the pid: two runs of the suite on one host
   no longer read each other's sessions as live.

## Phases

- [x] Phase 1 — the pattern, the session ids, the test, and the ticket's Resolution:
  `crates/relais/tests/programme_watch.rs`

No release note: only a test changes.

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| before: `CI=1 cargo nextest run -p relais --test programme_watch --retries 0 --no-fail-fast` | red | 20 of 29 failed, all with `CI has no working pgrep` |
| new test with the fixed pattern put back, in the probe, then in `probe_pattern` | red | red both times: `another process's probe is not ours`; the second also fails the 22 tests that ask the probe |
| new test with the closing word removed | red | red, same assertion |
| before the session ids: two nextest runs of the file at once, 3 times | red | 6 of 6 runs failed, with `alive` for `dead` and `no .exit file` |
| after: two nextest runs of the file at once, 10 times | 20 green runs | 20 green |
| after: the same nextest command with `--success-output immediate`, 20 times in a row | 20 green runs, no `skipped:` line in any output | 20 green, 30 of 30 each, no `skipped:` line |
| after: `CI=1 cargo test -p relais --test programme_watch`, 20 times in a row | 20 green runs, no decoy left behind | 20 green; `pgrep -f '9f8e7[d]'` exits 1 |
| after: the whole suite once under nextest with `CI=1` | no `programme_watch` failure | 4926 of 4926 passed, 877 s on a loaded host |

## Rollback

Revert the commit; only a test file changes.

## Decision log

- 2026-12-25: a pattern per process over a nextest test group or a lock file,
  because it removes the sharing and needs no runner configuration.
- 2026-12-25: written by hand, not by a relais run: a fix of a few lines.
- 2026-12-25: scope grew. The commit gate `ban-terms` refuses a test that
  prints "skipped" and returns, and judges the whole staged file, which held 26
  of them. They now fail when `pgrep` or perl does not work, with or without
  `CI`: `require_pgrep()` replaces `pgrep_works()`, and `detached_pid()` panics.
  Rewording the message would have passed the gate and kept the silent pass that
  hid this collision outside CI.
- 2026-12-25: a non-goal became Behaviour 4. The plan left two suites at once
  aside; 2 of the 20 nextest runs then failed, with the failures that two runs
  at once reproduce every time. What the other process was is not known.
- 2026-12-25: `detached_pid()` waits 30 s for perl, not 5 s, since a miss now
  fails the test.

## Outcome

The tests of the file pass under nextest, alone, beside a second run of
themselves and in the whole suite. Two resources were shared through the host's
process table, not one: the probe's pattern and the session ids.

## Implementation review

- implementation-review: approve on the Delta; round 1's empty Observed cells and stale Behaviour fixed (70k + 38k tokens, 42 s + 61 s).
- backend: approve on the Delta; the test now queries the asked pattern, perl gets 30 s (66k + 20k, 52 s + 14 s).
- lang:rust: approve twice; the spawn error stays typed (48k + 16k, 22 s + 9 s).
- unix: approve twice, no finding (48k + 16k, 19 s + 6 s).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=59d1371a5b73 -->
