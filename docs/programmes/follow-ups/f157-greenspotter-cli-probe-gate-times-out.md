+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The `greenspotter-cli-probe` pre-push gate times out building

## Question

Filed from f97's session's final answer (PR #926). Its local pre-push `greenspotter-cli-probe` gate timed out while building, and the push went on with the gate deferred to CI. The gate is advisory: `greengate.conf` sets it to `warn`, heavy. What makes the build exceed the gate's timeout on a loaded host, and should the gate build a binary it can reuse, get a longer timeout, or move out of the pre-push set?

## Look at

- `greengate.conf`, the `greenspotter-cli-probe` line (pre-push, `warn`, heavy).
- `greenspotter.toml`, the command lines the probe checks.
- The session's push output on PR #926: the timeout and the build it was waiting on.

## Answer looks like

A Resolution that names the cause of the timeout (the build, or load on the host), and the change that keeps the probe from timing out on a loaded host, or a reason to leave it deferred to CI as it is now.

## Resolution

gist: the probe times out on its own cold `cargo build`, against greenspotter's fixed 10-minute build limit; no change, the gate stays advisory.

**Cause: the build, made worse by load.** `greenspotter cli-probe` runs the
`[[cli.programs]]` `build` (`cargo build -q --bin relais`) with a fixed 10-minute
limit (its own `--help`: "an argv array, from the root, no shell, 10 minute
limit"). A fresh worktree has an empty `target/`, so the build is a cold debug
build of the workspace. Measured here on a warm-ish checkout (main's `target/`,
a few commits stale) on a loaded host: 4 min 14 s, all five checks PASS. A cold
tree under load runs past 10 minutes. The probe itself takes seconds.

**Why no change.**

- The limit is greenspotter's, not configurable from `greenspotter.toml`, and
  the build argv has no shell, so it cannot point at another target dir.
- The gate line sits inside the vendored `greengate:pack` block for greenspotter
  (`greengate.conf`), regenerated from the pack: a local edit (a longer
  timeout, moving it out of pre-push) is overwritten at the next pack bump.
- It is `warn`, `heavy`, so a timeout never blocks a push, and the check is
  about `-h`, `--help`, `--version` and exit 2, which change rarely.

**Correction to the ticket's premise:** the push was not "deferred to CI".
`.github/workflows/ci.yaml` runs `greenspotter sync --check` and
`greenspotter check .` but not `greenspotter cli-probe`, so nothing runs the
probe when the local gate times out. If a probe in CI is wanted, it belongs after
a step that has already built the debug binary, and is a ticket of its own;
upstream, a configurable build limit or reuse of an existing binary is a
greenspotter change.
