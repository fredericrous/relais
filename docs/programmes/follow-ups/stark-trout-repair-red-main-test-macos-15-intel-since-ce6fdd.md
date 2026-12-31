+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test (macos-15-intel) since ce6fdd9a3

## Question
Main CI of repository relais has been red since ce6fdd9a3 (merge of PR #1841). Red job: `test (macos-15-intel)`.
Failing run: https://github.com/greenharness/greenlift/actions/runs/53015271199

Find why the job fails on main and repair it, so main goes green.

## Look at

- The log of the failing run above, the `test (macos-15-intel)` job.
- The diff of ce6fdd9a3 and the commits just before it.
- Whether the failure is a test the change broke or a flaky or platform-specific test.

## Answer looks like

- A merged PR in relais that makes `test (macos-15-intel)` pass on main, with the cause named in the PR.
- If the failure is flaky, a fix that removes the flake, not a rerun.
