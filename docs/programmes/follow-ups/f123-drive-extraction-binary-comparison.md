+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The f104 extraction was not compared byte for byte with the old binary

## Question

Filed from f104's session's final answer (PR #931). Its plan named a comparison of the old and new binaries on exit code, stdout and stderr for the drive paths that `pass`, `start_run` and `drive_with` cover. That comparison was not run. The drive integration tests pass, and the reviewers read the moved blocks for statement and check order. Should the comparison be run now on a fixture programme, and does it show any difference?

## Look at

- The f104 plan, `docs/plans/2026-12-12-drive-functions-under-100-lines.md`, for the comparison step and the fixture it names.
- `pass`, `start_run` and `drive_with` in `crates/relais/src/cli/programme/drive.rs` and their helpers `skip_reason`, `next_attempt`, `start_failed` and `finish`.

## Answer looks like

Either a Resolution that records the old and new binaries giving the same exit code, stdout and stderr on the fixture drive paths; or a Resolution that names the path where they differ and files the fix.
