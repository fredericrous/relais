+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The drive.rs extraction was not checked by an old/new binary diff

## Question

Filed from f104's final answer (`follow-ups`, 2026-12-13, PR #931). The plan for cutting `pass`, `start_run` and `drive_with` in `crates/relais/src/cli/programme/drive.rs` under 100 lines planned an old/new binary comparison of exit code, stdout and stderr, and the session did not run it. The drive integration tests (`programme_drive.rs`) pass and the reviewers read the moved blocks for statement and check order, so the behaviour is covered by reading and tests, not by the comparison. Should that comparison be run now against the merged build, to confirm the extraction changed nothing observable?

## Look at

- `docs/plans/2026-12-12-drive-functions-under-100-lines.md`: the planned comparison and the line "Not run: the old/new binary byte comparison and the `head -c0` broken-pipe run".
- The merged change, PR #931 (merge commit `634dc820`), and its parent for the old binary.

## Answer looks like

Either the comparison run on the old and new binaries for a few drive invocations (no run, a run with pending tickets, a failing spawn), with the exit code, stdout and stderr equal; or a Resolution that says why the drive tests suffice and what would show a difference.
