+++
type = "task"
mode = "afk"
status = "open"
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
