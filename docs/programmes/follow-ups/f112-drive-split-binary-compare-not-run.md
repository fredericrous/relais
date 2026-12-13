+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# f104's planned binary comparison was not run

## Question

Filed from f104's final report (`follow-ups`, 2026-12-13, PR #931). The plan for cutting `pass`, `start_run` and `drive_with` in `crates/relais/src/cli/programme/drive.rs` below 100 lines called for an old/new binary comparison of exit code, stdout and stderr. It was not run. The drive integration tests pass and the reviewers read the moved blocks for statement and check order, but no byte comparison was taken. Should that comparison be run now, on the commit before #931 and on main, to confirm the extraction changed no output?

## Look at

- The f104 plan, `docs/plans/2026-12-12-drive-functions-under-100-lines.md`, for the comparison scenarios it named and the PR body of #931, which records the skip.
- `drive.rs` at the commit before #931 (`634dc8209^`) and at `origin/main`, to build both binaries.

## Answer looks like

Both binaries run the same drive scenarios named in the plan. Exit codes, stdout and stderr match byte for byte, or each difference is named and traced to a line. The result goes in this ticket's Resolution.

## Resolution

Open.
