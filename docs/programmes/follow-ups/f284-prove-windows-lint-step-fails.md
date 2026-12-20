+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Prove the Windows lint step fails

## Question

Filed from [f220](f220-slots-viewer-later-work.md)'s final answer (PR #1233).
That PR added `make lint-windows`
(`cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`)
and a step in CI's Linux lint job. No run has shown that the step goes red
on a warning that only the Windows target sees. Its plan listed this check as
not run, along with the time the step adds. PR #1233's lint job took 2m18s,
well inside its 25-minute timeout. Does the step fail when it should?

## Look at

- `docs/plans/2026-12-19-slots-viewer-later-work.md` (Verification).
- `Makefile` (`lint-windows`) and the lint job in `.github/workflows/`.

## Answer looks like

A scratch PR adds an item used only by `#[cfg(unix)]` code with no gate. The
lint job's Windows step goes red on it, and the PR is closed unmerged. The
Resolution links that failed run and records the time the step adds.
Otherwise, fix the step so that it fails.
