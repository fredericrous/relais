+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test (macos-15-intel) since 89a07c990

## Question

Main CI of relais has been red since 89a07c990. Red job: `test (macos-15-intel)`.
Failing run: https://github.com/greenharness/greenlift/actions/runs/53115582122
(the same run also shows `test (ubuntu-latest)` red). Find the cause and repair main.

## Look at

- The failing run's log for the `test (macos-15-intel)` job: which test fails, and its output.
- The change in 89a07c990 and the commits after it.
- Whether the failure is platform-specific or flaky (a rerun, later green runs on main).

## Answer looks like

A PR that makes `test (macos-15-intel)` green on main again, with a regression test where the cause is a code fault, and a one-line note of the cause.
