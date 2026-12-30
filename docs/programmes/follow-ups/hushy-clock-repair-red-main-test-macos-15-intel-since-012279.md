+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repairs_main = true
repos = ["relais"]
+++
# repair red main: test macos-15-intel since 012279a94

## Question


Main CI of relais has been red since 012279a94: job `test (macos-15-intel)` fails.
Failing run: https://github.com/greenharness/greenlift/actions/runs/52726208405

## Look at

- `gh run view 52726208405 --log-failed` for the `test (macos-15-intel)` job on 012279a94.
- The commit 012279a94 and what the failing test exercises on macOS Intel.

## Answer looks like

`test (macos-15-intel)` reads `conclusion: success` on main in a run after the
fix, or the failure is shown to be a runner fault and a ticket names its cause.

## Resolution

gist: no code fault; two known flakes made the job red, and it has been green on main since 0f83bc117.

012279a94 is a docs-only merge (#1703, a follow-ups ticket), so it cannot
have broken a Rust test. The red came from two different tests, each
already tracked by an open follow-up:

- Run 52726208405 (012279a94), job 163184286142:
  `runner::tests::native::an_agent_that_never_stops_ends_at_the_wall_timeout`
  ended `BudgetExhausted` (`Work { suspended_ms: 0 }`) instead of
  interrupted. This is
  [The native wall timeout test ends on its work budget](speedy-monk-the-native-wall-timeout-test-ends-on-its-work-bu.md).
- Runs 52729466206 (f625fb87e) and 52735899272 (83a850557), jobs
  163195416600 and 163217070802: `a_pending_key_with_no_process_is_retried_once`
  (`crates/greenlift/tests/programme_drive.rs`) missed `event done t1` on
  its second pass. This is
  [The pending key retry test is flaky on ubuntu](glib-mango-the-pending-key-retry-test-is-flaky-on-ubuntu.md),
  which already names both runs.

`test (macos-15-intel)` reads `conclusion: success` on main in all 22
completed CI runs from 303e0756b (52737317519) to ff56d8bd9 (52795383491)
but one, e8162d49f (52792837791), where it was `cancelled`. The later red
runs (0c5fa79b7, e8162d49f) fail `test (ubuntu-latest)`, not this job.

The races themselves are left to those two tickets; this one files
nothing new.
