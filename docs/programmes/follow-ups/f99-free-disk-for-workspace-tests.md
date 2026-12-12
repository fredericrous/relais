+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: no new check; the build that filled the disk no longer runs on the host, and relais's own verify runs already hold at a disk floor.

Measured 2026-12-12: `df -h /` reads 21 GiB free of 466 GiB (96% used), 1 GiB above the tick's 20 GiB floor.

- The push that failed (t22, #791) ran `cargo test` on the host at pre-push. The host stopped running the suite at commit and push with `skip cargo-test` (#807, ADR-0100); the suite later became the cluster gate `cargo-test-linux` (t34, ADR-0104, 2026-12-11; `greengate.conf`: `platform=x86_64-linux`, `set executor cluster`). A push from this machine no longer builds the workspace tests, so the 3 GB `target/` it filled is not built on a push.
- The remaining host builds are relais's own: `relais verify` and `amont run --stamp pre-commit-cargo-test`. The heavy lease already holds a command at a disk floor (`DiskCheck`, `greenlift_core::disk`, `DEFAULT_MIN_FREE_BYTES` 8 GiB, `disk_wait_seconds` 600), and says "still waiting for <volume> to rise above the floor (N available, floor M)". The tick's floor (`programme/disk_floor.rs`, 20 GiB, `RELAIS_DISK_FLOOR_GIB`) starts nothing, pages once and sweeps worktrees below it. Both name the cause.
- A hand `cargo test` in a worktree is the person's or a session's own build: neither relais nor the push gate runs it, so no check could refuse it. `worktree-sweep` stays the answer there, and the tick already runs it below the floor.
- Capping or clearing a worktree's cache in the build would cost a full rebuild on every run for a case the cluster gate removed. Not taken.

What would reopen it: a host `cargo test` that fails with "No space left" while `df` was above 8 GiB at its start, which would mean the 8 GiB estimate is too small for a workspace build, not that a new check is missing.
