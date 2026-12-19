+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: The old/new binary comparison was run and shows no difference: exit code, stdout and stderr match on every drive invocation, bar the order of `held` lines, which varies between two runs of the same binary.

Run 2026-12-18. Old binary: `b231eaf40` (parent of #931, merge `634dc820`). New binary: `634dc8209`. Both built with `cargo build -p relais --locked`, run twice each on the `programme_drive.rs` fixture (a repository with a bare origin, tickets t1-t3 ready and t4 blocked, and a fake `claude` answering t1 `DONE`, t2 no report, t3 `HELD`), with the state, config and slot directories scratch and UUIDs and timestamps normalised.

Invocations, each with exit code, stdout and stderr compared separately: `--dry-run`; a pass under `relais orchestrator stop`; a pass whose spawn fails (`PATH=/usr/bin:/bin`, no `claude`: exit 1, three `failed` lines, `pass: 0 launched, 0 events, 0 held, 3 failed`); a real pass launching t1-t3; a second pass folding the three reports into events and `held` lines; a third pass; a `--dry-run` after; a pass on a `proposed` map; and `--dry-run` and a real pass piped into `head -c0`.

Result: exit codes, stderr and stdout bytes are equal in every case but one. The second pass prints its three `held tN` lines in a different order from one run to the next, and old-versus-old differs the same way as old-versus-new, so it is the order of ended sessions, not the extraction. Every other file is byte-identical across the two binaries.

Limit: the `head -c0` runs exit 0 with empty stderr on both binaries, but the output is small enough that the write may complete before `head` exits, so they do not prove the broken-pipe path was reached. Nothing in the extraction touches it.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f112-drive-split-binary-diff-not-run.md
