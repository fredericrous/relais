+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the old and new drive binaries give the same exit code, stdout and stderr on 16 fixture drive paths; no fix to file.

The comparison f104's plan named, run now on the two trees of #931: the old
binary is the merge base `9ed4e408b`, the new one the branch tip `89cecccc7`
(only `drive.rs` and docs differ between them), each a debug build of
`-p relais --locked`. Each scenario ran on a freshly built fixture programme
(a repository with a bare origin, tickets t1 to t4 and a fake `claude` on
`PATH`, the layout of `programme_drive.rs`), at the same scratch path for both
binaries, with a scrubbed environment and a fixed git date. Exit code, stdout
and stderr were compared as separate byte streams; the only normalisation is
the session UUIDs, which are random per launch.

| Path | Variants | Exit | Result |
|---|---|---|---|
| clean pass (three launches) | text, `--json` | 0 | identical |
| dry run | text, `--dry-run --json` | 0 | identical |
| skip: orchestrator stopped | text, `--json` | 0 | identical |
| skip: map proposed | text, `--json` | 0 | identical |
| skip: pause holds | text, `--json` | 0 | identical |
| skip: local work in the checkout | text, `--json` | 0 | identical |
| failed pass (launch cannot start, no `claude`) | text, `--json` | 1 | identical |
| broken pipe (stdout into `head -c0`), clean and dry | text | 0 | identical |

That is 48 comparisons (16 scenarios, three streams each), all equal. A run of
the same binary against itself first showed the harness sees nothing but the
UUIDs.

Not compared, and why: the interrupted pass (a signal at a chosen step is not
reproducible through the binary; the unit tests `Interrupting` in `drive.rs`
cover the order of effects there) and the busy drive lock (held through a
private flock, as the integration test does). Both are covered by tests that
pass on `main`; nothing in this run contradicts them.

The harness was a throwaway script in `/private/tmp`, not added to the
repository: `programme_drive.rs` already holds the same fixture as a test.
