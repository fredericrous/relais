+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test macos-15-intel since e2a87e3b4

## Question
Main CI of relais has been red since e2a87e3b4. Red job: `test (macos-15-intel)`.
Failing run: https://github.com/greenharness/greenlift/actions/runs/52910304238
Find why that job fails on main and repair it.

## Look at
- The failing run's log for `test (macos-15-intel)` (`gh run view 52910304238 --log-failed`).
- The change in e2a87e3b4 and the commits after it; whether the failure is macOS-intel specific or a flaky test.

## Answer looks like
A PR that turns `test (macos-15-intel)` green on main, with the cause named in the PR body.

## Resolution

gist: already repaired by #1794: the origin-view note test asserted git's exit status, which Apple's git reports as 1, not 128; no further code change.

decided-by: agent (ADR-0080)

Run 52910304238 (e2a87e3b4) failed one macOS test,
`frontier_heads_every_line_of_its_origin_view_note`, added by #1789. It
asserted that git exits 128 on an emptied tree object. Apple's git 2.50.1 and
the macOS runner exit 1. [#1794](https://github.com/greenharness/greenlift/pull/1794)
(merged 2026-12-31T06:17Z, before this ticket's session) stops the assertion
before the number.

Observed:

- `test (macos-15-intel)` read `success` on #1794's merge commit, fd5bf2df36
  (run 52914660531).
- It read `success` again on ecf282c161 (run 53117789855, job 164486116443),
  where the test's own line reads `ok`.

The job has failed since on other tests, which this red does not cover:

- `a_second_ctrl_c_ends_the_wait_for_a_killed_read_s_output` at 89a07c990
  (run 53115582122); it passed in run 53117789855.
- `a_pending_key_with_no_process_is_retried_once` and
  `a_probe_answers_on_a_listener_and_fails_on_a_closed_port` at 5c7fbbf88
  (run 53116133311).
