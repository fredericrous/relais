+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: yes; a SIGINT or SIGTERM to `relais programme tick` or `drive` now ends the read probe it waits for, and the command exits about 0.1 s later (measured), not at the probe's 300 s wall.

- How the signal reaches the probe. The tick's handler (`interrupt::defer`) records the signal and raises a flag. The read probes (`launches`, `frontier`, `capacity`) go through a new method, `Relais::probe`, which hands that flag to `run_with_timeout`; it looks at the flag every 20 ms at most, kills the probe's process group and returns an `Interrupted` error. The hourly reap's own `launches` probe passes the flag too.
- What still waits. `claim`, `launch` and `release` take no flag, since one cut short would leave the claim in doubt: a signal waits for them, up to their 300 s wall.
- What it says. A map cut while being prepared is `skipped: interrupted` in `pass.log`, not `failed:`; one whose `capacity` probe is cut in the start walk reads `N ready, interrupted`. A cut reap is `interrupted` in `reap.log`. No other map is prepared, nothing starts, and the exit is 130 or 143.
- Measured on 2026-12-25 with the real binary and a fake `git` that hangs inside one chosen probe (`crates/relais/tests/programme_drive.rs`), from the signal to the exit: SIGTERM in `launches` 126 ms, SIGINT in `frontier` 91 ms, SIGTERM in `capacity` 150 ms, SIGTERM in the reap's probe 122 ms. With the flag taken out, each is still running after 10 s.
- Not changed: the git processes a killed probe leaves behind ([t69](t69-killed-probe-leaves-no-git.md)).
