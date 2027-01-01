+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a command that traps the logout signal still ends the cutover job failed

## Question

After still-chalk (greenlift PR #1869, merged as 7758d28059), a logout during the stop, drain or freeze phase of `scripts/greenlift-cutover.py` resumes the job instead of ending it `failed`. One case is left: a command that traps the logout signal and exits non-zero before the cutover job receives its own signal still ends the job `failed`. Check what `relais` and `greenlift` do on SIGTERM: do they trap it and exit non-zero? If either does, make the job read that exit as an interruption and resume, or record why it cannot. Add the case to the `logout` scenario in `scripts/greenlift_cutover_scratch.py`. Filed from the leftovers of still-chalk.

## Resolution

gist: no `relais` or `greenlift` command the cutover job runs in stop, drain or freeze traps a logout signal, so the job needs no change; a scratch probe pins it.

Read from source at relais v0.125.0, greenlift v0.129.0 and main: handlers come only from `interrupt::defer` (`programme` verbs, `wait`) and `on_stop_signals` (interactive `slots`, `programme waits`). `orchestrator stop` and `start`, `slots --once`, `coordinator stop`, `doctor` and `migrate` install none, so each dies of SIGTERM, SIGHUP or SIGINT and the job reads it as a signal and resumes. (The job does not check how `coordinator stop` ended: `freeze` goes on either way.) Reading a non-zero exit as an interruption would hide real failures, so the job is unchanged.

The `logout` scenario in `scripts/greenlift_cutover_scratch.py` gains a third part that signals each of those commands and requires it to end by the signal. Plan: `docs/plans/2027-01-01-cutover-commands-do-not-trap.md`.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/gamy-reef-a-command-that-traps-the-logout-signal-still-end.md
