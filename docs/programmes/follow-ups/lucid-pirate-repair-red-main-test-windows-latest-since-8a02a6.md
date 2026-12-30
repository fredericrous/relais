+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test (windows-latest) since 8a02a6734

## Question

Main CI of relais has been red since 8a02a6734 (merge of PR #1688). The red job is
`test (windows-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52697158653

Since sha: `8a02a6734fbd86101457dd17931d20a7ce30361b`.

## Look at

- The failing run's `test (windows-latest)` job log (run 52697158653): the first failing test and its assertion.
- The diff of 8a02a6734 against its parent, for the code the failing test exercises.
- Whether the failure reproduces on Windows at origin/main; fix the cause, do not skip the test.

## Answer looks like

- Main is green again: `test (windows-latest)` passes on a main push after the fix lands.
- The fix is a PR that names this ticket, merged on green CI.
