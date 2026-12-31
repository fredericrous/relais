+++
type = "task"
mode = "afk"
status = "open"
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
