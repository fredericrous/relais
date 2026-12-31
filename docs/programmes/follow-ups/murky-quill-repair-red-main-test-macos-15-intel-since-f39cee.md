+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repairs_main = true
repos = ["relais"]
+++
# repair red main: test macos-15-intel since f39cee2cf

## Question

Main CI of relais has been red since f39cee2cfe (merge of PR #1762): the red
job is `test (macos-15-intel)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52863998205 (CI,
conclusion failure, head f39cee2cf). Job:
https://github.com/greenharness/greenlift/actions/runs/52863998205/job/163652599175

The later CI run at 1936370ed (https://github.com/greenharness/greenlift/actions/runs/52866702737)
also failed only `test (macos-15-intel)`. Main HEAD was 4f385d5163 when this
ticket was filed, with its CI still running.

Why does `test (macos-15-intel)` fail on main since f39cee2cf, and what repair
makes main green again?

## Look at

- `gh run view 52863998205 --repo greenharness/greenlift --log-failed` for the
  `test (macos-15-intel)` job on f39cee2cf.
- The commits between 464efd4417 and f39cee2cf, starting with PR #1762, and
  what the failing test exercises on macOS Intel.

## Answer looks like

`test (macos-15-intel)` reads `conclusion: success` on main in a run after the
fix, or the failure is shown to be a runner fault and a ticket names its cause.

## Resolution

gist: a flaky test, not a product bug: t3 now records a pid no process holds, so the test never asks `pgrep`.

The red job failed one test,
`cli::programme::drive::tests::the_typed_launch_rows_are_the_rows_the_command_prints`
(runs 52863998205 and 52866702737). The test reads the launch rows twice,
typed and printed, and compares them. Its t3 record had no pid, so each read
judged t3 by `session_in_argv`: a `pgrep -f` with a 2 s budget, where a
failed probe reads as running so that no claim is released on a guess. On
the loaded Intel runner one read's `pgrep` overran its budget and saw t3
`Running`, and the other got no match and saw it `Ended`. A `pgrep` stub that
fails once and then answers no-match reproduces the CI assertion exactly.
The fix records `u32::MAX - 7` as t3's pid, which `procs` reads as dead on
every platform, and pins t3's state to `Ended`. The test now passes under
that stub, and a logging stub records zero `pgrep` calls.
Plan: `docs/plans/2026-12-31-launch-rows-test-no-pgrep.md`.

Main was also red on other tests in this window. They are not covered here:
`a_pending_key_with_no_process_is_retried_once` and
`quiet_watch::a_heartbeat_arrives_within_six_seconds` failed on the Intel
job, and the ubuntu red is the hearty-pebble ticket.
