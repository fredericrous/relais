+++
type = "task"
mode = "afk"
status = "open"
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
