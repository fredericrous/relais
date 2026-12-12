+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The host runs out of disk during workspace test builds

## Question

Filed from t22's Resolution (`relais-modularise`, 2026-12-10, PR #791). The first push of the verify split failed when the whole machine ran out of space during the workspace test build: 341 MB free of 466 GB. The session cleared its own worktree's 2.9 GB build cache and the retry passed. The free space stayed at 3–7 GB afterwards, and several other worktrees hold 3–8 GB each, so other sessions' workspace test runs have little room. Should the workspace test build clear or cap its cache, or should worktree-sweep run before a build when disk is low?

## Look at

- t22's Resolution and its plan `docs/plans/2026-12-10-split-verify-mod.md`, for the failed push and the cleared cache.
- The `worktree-sweep` skill: it removes worktrees whose work is merged and released, and it is the existing answer for "disk is tight".
- `df -h /` and the size of each worktree's `target/` directory, before and after a workspace `cargo test`.

## Answer looks like

Either a disk-floor check before a workspace test build, which refuses or sweeps below a stated floor with a message that names the cause, with a test; or a Resolution that says why the build should keep its cache and what settles it (for example, a measured floor below which the build fails).
