+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A group-wide signal ends the tick as interrupted

## Question

Filed from [t70](t70-signalled-tick-leaves-at-once.md)'s final answer (PR #1403), a reviewer's finding left untested. t70 makes a signal to the tick end its read probe and logs the map as `skipped: interrupted`. Under a supervisor that signals the whole process group or control group (systemd's default `KillMode=control-group`, and a pod's termination), the probe may die of the signal before the tick sees its own flag. The map would then read `drive failed` instead of `skipped: interrupted`. Should a probe that dies of a signal while the tick's flag is raised (or raised within the probe's wait) be read as interrupted, and does the homelab tick ([zigzag-horse](zigzag-horse-homelab-runs-a-tick.md)) need it?

## Look at

- `Relais::probe` and `run_with_timeout` in `crates/relais/src/cli/programme/`: how a child's signal death is mapped to an error, and when the interrupt flag is read.
- `interrupt::defer`: the order in which the handler sets the flag and the child receives a group-wide signal.
- `crates/relais/tests/programme_drive.rs`: t70's fake-`git` tests, which signal the tick alone.

## Answer looks like

A merged change, with a test that signals the tick's whole process group while a fake probe runs, asserting `skipped: interrupted` in `pass.log` (not `failed:`) and exit 130 or 143.
