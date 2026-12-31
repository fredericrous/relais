+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a restarted cutover job can revert while a killed install still runs

## Question

After a real SIGKILL during step 7, `greenlift install` keeps running for its remaining seconds (heavy-barn). If the job restarts inside that window, the revert can end `revert_failed`, because the orphan recreates `~/.local/state/greenlift` after the revert moved the state back. Make the cutover receipt record the install's process group before the install starts, and have a restarted job end or wait for that group before `freeze_for_revert`. Add the overlap case (kill, then an immediate kickstart, with the orphan past its plugin install) to `scripts/greenlift_cutover_scratch.py`, where it ends `revert_failed` today.

## Look at

- heavy-barn's Resolution (its table of restart timings, and the `revert_failed` case).
- `scripts/greenlift-cutover.py`: the receipt, the install step and `freeze_for_revert`.
- `scripts/greenlift_cutover_scratch.py`: the kill-and-restart cases, and how the `claude` wrapper stretches the plugin install.

## Answer looks like

- The receipt names the install's process group before the install runs, and a restarted job ends that group or waits for it before `freeze_for_revert`.
- The overlap case is a scratch case: a kill, then an immediate `launchctl kickstart`, with the orphan past its plugin install. It ends `reverted` with no stray `~/.local/state/greenlift`, not `revert_failed`.
- The existing hazy-glider and after-the-install cases still pass, and `relais programme check` exits 0.

## Resolution

gist: a restarted cutover job now waits for the killed job's install, which holds an inherited lock, before it reverts; the overlap case ends `reverted`.

The ticket asked for the install's process group. That is not enough: `greenlift install` runs each `claude` step in a process group of its own. So the install runs behind a `/bin/sh` gate in a session of its own, holding `install.lock`. The receipt records the session before the gate lets the install start. The revert waits while the lock is held, and after 900 s kills the holders, with their session when one of them is in it.

Checked on 2026-12-31 on this Mac, with the installed relais 0.125.0+fabric.1 and the greenlift 0.129.0 release: the `overlap` scratch case ends `revert_failed` with the old job and `reverted` with the new one, and `signals`, `term` and `swap` pass. The same overlap on a real launchd job over a scratch home, restarted by `launchctl kickstart`, ended `reverted` with only the seeded files in `~/.local/state/greenlift`. A probe script outside the repository drove that run.

