+++
type = "task"
mode = "afk"
status = "open"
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
