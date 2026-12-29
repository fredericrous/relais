+++
type = "task"
mode = "afk"
status = "closed"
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


## Resolution

gist: duplicate of sunny-hazel, fixed by PR #1636; the Windows-target clippy step failed on a test-only setter that only unix tests call.

Cause, from the failed job log of run 52537937050: step `clippy on the Windows
target` (`make lint-windows`) failed with `method set_origin_reads_wall is
never used` at `gitgate.rs:493`, added by PR #1618. fmt and the Linux clippy
passed. Not a flake: `make lint-windows` reproduced it locally on dadebc5408
and passed with `#[cfg(all(test, unix))]` on the setter, the change PR #1636
(sunny-hazel) merged first. After it, CI run 52567323678 on a9fa67d66 has the
lint job `conclusion` success (read from the run). No code change here.
