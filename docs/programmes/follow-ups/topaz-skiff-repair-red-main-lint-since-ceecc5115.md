+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main lint since ceecc5115

## Question

Main has been red since ceecc5115f1782c056d58ae258f29ffbd551a592 (merge of PR
#1618). The red job is `lint (fmt, clippy -D warnings)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52537937050 (CI,
conclusion `failure`). Why do `cargo fmt --check` or `clippy -D warnings` fail
at that commit, and what turns main green?

## Look at

- `gh run view 52537937050 --repo greenharness/greenlift --log-failed` for the
  fmt or clippy diagnostic.
- The diff of ceecc5115 (PR #1618) against its parent, for what first reached
  the lint.

## Answer looks like

A PR that makes `lint (fmt, clippy -D warnings)` pass on main, with the cause
named from the failed-job log. The job `conclusion` is read from the run, not
from `--exit-status`. If the failure is a flake, its own ticket is filed.

