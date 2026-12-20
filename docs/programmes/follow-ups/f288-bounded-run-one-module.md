+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# run_bounded and reap's timeout runner share one module

## Question

Filed from [t51](../fleet-orchestrator/t51-frontier-no-fetch-hangs-agents-many-nodes.md)'s implementation review. `run_bounded` (the tick's read probes, `cli/programme/drive.rs`) and reap's `run_with_timeout` (`reap.rs`, `LAUNCHES_WALL`) map a wall onto a process group in two places. Should both live in one small module, once the split of `cli/programme` from relais-modularise t36 lands?

## Look at

- `crates/relais/src/cli/programme/drive.rs`: `run_bounded`, `PROBE_WALL`.
- `crates/relais/src/cli/programme/reap.rs`: `run_with_timeout`, `LAUNCHES_WALL`.
- The t36 split in the relais-modularise programme (`docs/programmes/relais-modularise/`): wait for it to close before moving code.

## Answer looks like

A merged refactor, after t36 has closed, with one module that owns the wall and the process-group kill, used by both call sites, and no behaviour change: the existing tests of both pass unchanged. The Resolution names the module and the two call sites it replaced.
