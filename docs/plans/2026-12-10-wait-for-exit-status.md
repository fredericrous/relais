---
status: done
branch: prog/follow-ups/f71-clear-test-exit-status-race
repos: [relais]
adrs: []
ticket: relais:follow-ups/f71-clear-test-exit-status-race
plan-id: p-01M9GG0Q0S6XMNM23V03NR095K
---
# Wait for the exit status before reporting

## Review panel

👉 **Decide:** none — approve if `wait` waiting up to 30 s (2 s once the session is gone) for the status is right.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** no-pid and untokened cases bounded; zombie-safe and bound unit tests; stderr waiting line and unchecked-report warning.
**Verdicts:** round 1 4 approve-with-changes; round 2 2 approve, 2 approve-with-changes; 8 carried; words 756 → 981 (×1.30, fixes to wrong statements); remove 0, merge 0.
📄 Full reviews: [2026-12-10-wait-for-exit-status.reviews.md](2026-12-10-wait-for-exit-status.reviews.md)

## Picture

```
 session          detaching shell        relais programme wait
 print result                            poll sees a report: loop ends
 exit 0           (in `wait "$c"`)       today: read .exit once -> null
                  echo $? > S.exit       after: await_exit polls -> 0
```

The session writes its result before it exits, and the shell writes the
status after: `wait` must read the status after both.

## Goal

`relais programme wait` never prints `"exit": null` for a session whose
detaching shell writes its status. The v0.106.0 release run (47963976528)
failed on `programme_clear.rs:259` because `wait` ends its poll as soon as
the result file holds a report (`record::judge` returns `Reported`), then
reads `<session>.exit` once. The fake session prints its result and exits;
the shell writes `.exit` a moment later. A poll that lands between the two
reads an empty file: `exit: null`. `launch` itself has no race: its
`DetachedSession::try_end` ends only on the `.exit` file or a dead pid plus
a 1 s grace.

`exit: null` is not a valid answer here: `settle` drops a report when the
exit is non-zero, so a null hides a session that printed `DONE` and then
exited 1. The fix makes `wait` wait for the status.

## Non-goals

- `relais programme launches` and the drive pass: they list a state, never
  an exit status, and do not read `.exit`.
- `launch`'s own wait (`DetachedSession`), which already waits for `.exit`.
- Non-Unix: there is no detaching shell and no `.exit` file to wait for.

## Code review

- relais: backend, lang:rust, unix (tui left out: no TUI output or flag change)

## Behaviour

- New `record::await_exit(launches, record, bound) -> Option<i32>` in
  `crates/relais/src/programme/launch/record.rs`, beside `read_exit`:
  - returns `read_exit` at once on non-Unix (`#[cfg(not(unix))]`): no
    detaching shell writes `.exit` there, though the record has a pid;
  - when the record has no pid, polls for at most `EXIT_GRACE`, then returns
    `None` (a missing pid can be a failed second write of a session that
    runs, `record.rs:335`);
  - otherwise polls `<session>.exit` every 50 ms and returns the first
    status read;
  - while the session's pid is the same process
    (`procs::same_process(pid, started)`, with no start token believed only
    within `UNTOKENED_LIFE_SECS` of `launched_at`, as `liveness` does), it
    keeps waiting, up to `bound` in all;
  - once the pid is gone, it waits at most `EXIT_GRACE` (2 s) more for the
    shell's write, then returns `None`;
  - so a session whose shell was killed (the clear test's `kill_tree` hits
    only the launcher, not the detached shell) still ends in at most 2 s.
- `wait_command` (`crates/relais/src/cli/programme/launches.rs`) calls
  `await_exit(&launches, &record, EXIT_SETTLE)` in place of the one
  `read_exit`, `EXIT_SETTLE` = 30 s: a real `claude` may run its SessionEnd
  hooks after it prints the result. Past the bound, `exit` stays `null` as
  today, and `print_end` already says "ended without a report" or the
  report.
- No change to the JSON shape or the stdout text. On stderr: once the pid
  has been alive past 1 s, one line `relais: <id> <session> reported;
  waiting up to 30 s for its exit status`; when the bound passes on a record
  with a pid, `relais: warning: no exit status for session <s> after 30 s;
  its report is unchecked`. `await_exit` takes a callback for the first
  line so the unit tests stay silent.

## Phases

- [x] Phase 1: `await_exit` and its constants in `record.rs`; `wait_command`
  calls it; unit tests for `await_exit`; a deterministic integration test in
  `programme_clear.rs`; the ticket's Resolution.

## Tests

- Unit, `record.rs`:
  - a record with a live pid (a spawned `sleep`), the `.exit` file written
    by a thread after 300 ms: `await_exit` returns that status;
  - a record whose pid is gone (the spawned child `wait()`ed first: an
    unreaped zombie still passes `same_process`) and no `.exit`: returns
    `None` after about `EXIT_GRACE`, not `bound`;
  - a record with a live pid, no `.exit`, `bound` 300 ms: returns `None`
    in under `bound` + `EXIT_GRACE`;
  - a record with no pid and no `.exit`: returns `None` after about
    `EXIT_GRACE`.
- Integration, `programme_clear.rs`: the fake honours a `p_<tag>.linger`
  file by sleeping 3 s between printing its result and exiting. The test
  spawns `wait`, waits for `p_t1.started`, then opens the gate, as
  `a_driver_clears_with_three_running_and_the_next_one_adopts_them` does. A new test
  `wait_reports_the_exit_status_of_a_session_that_lingers_after_its_result`
  launches t1 detached with the linger file, runs `programme wait`, and
  asserts `exit == 0`. Before the fix it fails every run (the report is on
  disk for a whole second before the status); after, it passes.

## Decision log

- Wait for the status, not accept null: `settle` reads the exit to drop a
  report of a session that exited non-zero, so a null would pass a failed
  session's `DONE`.
- Bound 30 s while alive, 2 s once gone: the shell writes within
  milliseconds of the exit; the alive bound covers SessionEnd hooks without
  letting a hung session hold `wait` for the claim's full hold.
- Ctrl-C during the settle wait skips `release_claim`, as it already does
  during the poll loop: not changed here.
- As built (2026-12-10), keyed on the exit file, not on `actor` or the
  platform. `await_exit` returns `ExitRead::NoShell` at once when no `.exit`
  file exists: `spawn_detached` creates the file empty before the session
  starts, and nothing else does. `launch` sets `actor = true` for any
  `RELAIS_LAUNCHER`, a local fake included, so an `actor` check skipped the
  wait; the linger test found it.
- As built, `await_exit(launches, record, ExitWait, now, on_wait) -> ExitRead`
  (`Status`, `NoShell`, `Gone`, `TimedOut`). The timings are injected, so the
  unit tests run on 100–400 ms values (implementation review). The warning
  goes out only on `Gone` or `TimedOut` after a report, and says which:
  `no exit status for session <s> (it ended without one | it still ran after
  30 s); its report is unchecked`. The notice reads `ended; waiting up to 30
  s`, because it can come without a report.
- As built, one `pid_runs(record, now)` holds the pid and start-token rule
  for `liveness` and `await_exit` alike. With no pid, `await_exit` waits the
  grace only and does not `pgrep` every 50 ms.
- A report with no status still exits 0 with `"exit": null`, as before. The
  stderr warning says so; adding a `next:` line was dropped, because the
  session has ended.
- A new function, not `DetachedSession::try_end`: `wait` holds a launch
  record (pid, start token) read from disk, not the launcher's `Running`.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| unit | `cargo test -p relais --lib await_exit` | 4 pass; gone-pid case returns `None` in 2.0–2.5 s with `bound` = 10 s | as built 7 pass (live, gone, bound and notice, untokened, no pid, no exit file, standard timings) on injected 100–400 ms timings; the standard `ExitWait` pins the 2 s grace |
| integration | the linger test, before the fix | fails, `exit` null | as expected: `wait` built from main failed `left: Null, right: 0` |
| integration | the linger test, after the fix | passes | as expected, `cargo test -p relais --test programme_clear` 8 passed |
| loop | 200 runs of `a_driver_clears_with_three_running_and_the_next_one_adopts_them` on the final test binary, counted | prints 200 | `passed=200 failed=0 secs=1475` |
| stderr | the linger test's `wait` stderr | one "waiting up to 30 s" line; stdout JSON only | as expected: one `ended; waiting up to 30 s for its exit status` line, no warning, and the JSON parsed from stdout |
| suite | `cargo test -p relais --test programme_clear`, clippy, fmt | clean | as expected: clippy `-D warnings` and fmt clean |

## Features

- `features/work-programme-tickets.md`: new Rule "A waited-on session's report is printed with its exit status once the status is written, for a bounded time; a report left without a status is said to be unchecked." (added after the panel, at implementation review).

## Implementation review

- implementation-review (opus): approve-with-changes, then a Delta. Plan amended to the exit-file key; warning narrowed with a typed `ExitRead`; injected timings. 64k+78k, 76+21 s.
- backend (sonnet): approve-with-changes, then a Delta. Shared `pid_runs`; the exit 0 is recorded. Deliberate: no `next:`; `NoShell` stays silent (a follow-up narrows Rule 7); "ended" wording. 69k+82k.
- lang:rust (sonnet): approve-with-changes, then a Delta. `ExitRead`, `fs::exists`, private constants. Deliberate: an empty `why` string local to one match; "ended" wording. 38k+52k.
- unix (sonnet): approve-with-changes, then approve. The warning stays off for `NoShell`; the wording no longer claims a report. 42k+54k.

## Outcome

Phase 1 shipped. `programme wait` waits for the detaching shell's status: up to 30 s while the session runs, and 2 s once it is gone. A session with no `.exit` file returns at once. The race reproduced every time with a 3 s linger on the old `wait`. The clear test passed 200 times out of 200 on the fix. Follow-ups are in the inbox: `actor` is set by any `RELAIS_LAUNCHER`, and Rule 7's wording is to be narrowed for `NoShell`.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=ca111512d2e6 -->
