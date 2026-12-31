+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# check a real kill during step 7 leaves no greenlift install child running

## Question

On macOS, check whether a real kill of the cutover job during step 7 leaves the `greenlift install` child running and writing settings or plugins while the restarted job reverts. The job's launchd settings let children outlive it (`AbandonProcessGroup`), and [hazy-glider](hazy-glider-test-a-cutover-revert-after-a-kill-during-the-pl.md)'s test kills only after the install has exited, so it cannot show this case. Report what runs and what the revert finds.

## Resolution

gist: a real SIGKILL leaves `greenlift install` running for its remaining seconds, and launchd does not restart the job; a restart that overlaps the orphan can end `revert_failed`, because the orphan recreates `~/.local/state/greenlift` after the revert moved the state back.

Checked on 2026-12-31 on this Mac (Darwin 25.5, Intel), on scratch homes built by `Scratch` in `scripts/greenlift_cutover_scratch.py`: the old binary is the installed relais 0.125.0+fabric.1, the new one the greenlift 0.129.0 release, `claude` is the real 2.1.358, and the job is the real launchd agent `gui/501/greenlift.cutover` that `arm` bootstraps (`AbandonProcessGroup` true, `RunAtLoad`, no `KeepAlive`). A `claude` wrapper stretched the `plugin install greenlift@greenlift-local` step so the kill lands inside it; the kill is `launchctl kill SIGKILL`, the restart `launchctl kickstart`. The probe script stayed outside the repository.

What runs after the kill:

- The `greenlift install --claude --hooks --user --write` child and its `claude plugin install` survive. The child is reparented to pid 1 and keeps the dead job's process group. In the run left alone it finished its plugin step with exit 0, wrote `settings.json` once more 15 s after the kill, and exited about 18 s after it.
- The watchdog child sees its pipe close, thaws the tick loop and exits at once.
- The orphan does not hold `job.lock` (the descriptor is close-on-exec), so a restart takes the lock while the orphan still runs.
- launchd does not restart the killed job: no pid for 40 s. Without `KeepAlive` the next start is the next login's load, or a `launchctl kickstart` by hand.

What the revert finds, by when the restart comes:

1. After the orphan ended (kickstart 40 s later): `reverted`. `settings.json` is byte for byte the one from before, the half-written one is kept as `settings.json.replaced`, only `relais@relais-local` is enabled, the state is relais's real directory and the stop is lifted (`assert_reads_relais` passes). This is hazy-glider's case, now on the real launchd job.
2. Restart 0.5 s after the kill, the orphan still before its real plugin install: `reverted` and a clean end state, by ordering only. The revert's `claude plugin uninstall greenlift@greenlift-local` exited 1 (not installed yet), its `marketplace remove greenlift-local` then made the orphan's install fail (exit 1), and the orphan was still alive about 2 s after the receipt said `reverted`.
3. Restart 0.5 s after the kill, the orphan past its real plugin install: `revert_failed`. The revert removed the greenlift plugin and moved the state back at 08:46:16; at 08:46:24.9 the orphan's plugin step returned and 0.1 s later it created a fresh `~/.local/state/greenlift/ledger.sqlite`. `restore_moved` then refused to put `greenlift.rolled-back` back ("greenlift exists again"), so the receipt ends `revert_failed` and the orchestrator's stop stays in force until someone fixes it by hand and runs `relais orchestrator start`. `settings.json` and the plugins were back as before; the damage is the stray state directory and a stopped fleet.

So the answer to the Question is yes: the child keeps running and writing, and the revert neither waits for it nor ends it. The window is the orphan's remaining run, seconds, and only a restart inside it overlaps; an unaided kill is restarted only at the next login. When it does overlap, the failure seen is the safe one (`revert_failed`, fleet stopped), not a split fleet; whether an orphan's late `settings.json` write can land after the revert's restore was not reproduced in these runs. The fix (the receipt names the install's process group before the install runs, and the restart ends or waits for that group before `freeze_for_revert`) is a code change for its own ticket, with this overlap as a scratch-harness case.
