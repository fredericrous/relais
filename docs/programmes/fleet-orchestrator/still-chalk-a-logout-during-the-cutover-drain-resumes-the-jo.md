+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a logout during the cutover drain resumes the job, not failed

## Question


A logout that kills a command during the cutover drain ends the job as `failed` instead of resuming it. Nothing is changed when this happens. Make the job resume the drain (or record why it cannot) and test it in the scratch-`HOME` harness. Filed from the leftovers of salty-harbor (PR #1731).

## Resolution

gist: a logout that kills a command while `scripts/greenlift-cutover.py` stops, drains or freezes no longer ends the job as `failed`; the job resumes at the next login, or drains again when only the command was killed.

In the phases that leave nothing to undo (`stop`, `drain`, `freeze`):

- The job got the signal too: it keeps its plist and phase, logs `interrupted: <error>` and exits 1, and the next login resumes the drain on the same deadline.
- Only the command died of SIGTERM, SIGHUP, SIGINT or SIGKILL: the same process logs it, waits one poll and drains again. The 12 h drain wall and `cancel` still end the repeats.
- Any other failure still ends `failed`. So does a command that traps the signal and exits non-zero before the job has its own.

A kill in `clear` or later still reverts. A failing `ps` while thawing the tick loop no longer ends the job without an outcome.

The scratch-`HOME` harness has a `logout` case (`scripts/greenlift_cutover_scratch.py`), which covers both orders of the two signals, the next login, and the command killed alone. It passes with the v0.129.0 binaries and fails on the old script. No real logout was run. Plan: `docs/plans/2026-12-31-cutover-logout-resumes-drain.md`.
