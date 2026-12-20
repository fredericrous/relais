+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A signalled tick does not wait out a probe's wall

## Question

Filed from [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md)'s implementation review. A read probe passes no cancel flag to `run_bounded` (as `output()` did not), so it does not see Ctrl-C or a signal to the tick. A tick interrupted while a probe runs can therefore wait up to `PROBE_WALL` (300 s) before it exits. Should a signal to the tick end its running probe at once, so the tick exits as soon as it is signalled?

## Look at

- `crates/relais/src/cli/programme/drive.rs`: `run_bounded` and the cancel handling, if any, in the tick's round.
- The signal handling in the programme tick and its wait loop.

## Answer looks like

A merged change, with a test, after which a signal sent to a tick whose probe is running ends the probe and the tick within a few seconds, not at its wall. The test sends the signal during a fake long-running probe and asserts the tick's exit time. The Resolution states how the signal reaches the probe and the measured exit time.
