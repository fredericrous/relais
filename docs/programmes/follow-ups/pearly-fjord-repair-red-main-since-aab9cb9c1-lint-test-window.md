+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main since aab9cb9c1 (lint, test windows)

## Question

Main CI of relais has been red since aab9cb9c1
(aab9cb9c15240e7ee74791bc60c1282d31cc5c6e, the merge of PR #1542). Red jobs:
`lint (fmt, clippy -D warnings)`, at its step "clippy on the Windows target",
and `test (windows-latest)`. Failing runs:
https://github.com/greenharness/greenlift/actions/runs/52182142162 and, on
3507cda14, https://github.com/greenharness/greenlift/actions/runs/52187419062.

Both jobs of the second run fail to compile `greenlift-programme` (lib test) on
Windows: `cannot find type RunError in this scope`, at
`crates/greenlift-programme/src/programme/load.rs` lines 1988, 2049 and 2065.
The test module imports `greenlift_core::procs::RunError` under `#[cfg(unix)]`
(line 715), and those three uses are compiled on Windows too. What change turns
both jobs green?

## Look at

- `crates/greenlift-programme/src/programme/load.rs`: the import at line 715 and
  the uses at lines 1988, 2049 and 2065.
- `gh run view 52187419062 --repo greenharness/greenlift --log-failed`.
- The diff of aab9cb9c1 (PR #1542) against its first parent.

## Answer looks like

A merged PR after which `lint` and `test (windows-latest)` are green on main,
with the cause named in its body. A Windows-only failure gets a fix, not a skip.
