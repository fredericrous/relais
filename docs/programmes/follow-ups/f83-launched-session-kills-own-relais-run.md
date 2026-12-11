+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A launched ticket session ends its turn and kills its own relais run

## Question

`relais programme launch` runs a ticket as `claude -p`, and that session
exits when its turn ends. A ticket session that starts an in-place relais run
in the background and then ends its turn "waiting for the outcome" takes the
run's driver down with it. The run ends `interrupted` with `driver_gone`, and
the launch ends without a report (exit 4).

Seen on 2026-12-11 with f82, twice. Runs `run-6625c6c2f48aa-f8a2` and
`run-6625c7218e908-2073` ran in place in `relais-wt-f82-merge-commit` and
both ended `driver_gone` (pids 63650 and 8307). Sessions df520b35 and
e383c441 each ended their turn on "I'm waiting for its outcome". Only the
plan commit was left. (f80's run `run-6625b0e0c86aa-12750` was interrupted
for another reason: its worker agent was killed (`process_crash`) while the
session lived on. Not this bug.)

Make a launched session's relais runs survive its turn, or make the session
wait for them in the foreground. Options: the launch brief says so, the
relais skill detects a headless session (`claude -p`, or a launch
environment variable) and waits in the foreground, or `relais programme
launch` keeps the session alive while one of its runs is open.

## Look at

- The launch brief (`relais programme launch`; f79 changed it in #848) and
  the relais skill's guidance on background runs.
- How a run's driver is parented. The launch is detached from the
  launcher's tree, but a run started by the session is its child.
- The run events above, under `~/.local/state/relais/runs/`.

## Answer looks like

A merged fix, with a test that pins the new behaviour (the brief's text, the
skill's guidance, or launch holding the session while a run is open). The
live check is relaunching f82: its relais run must not end `driver_gone`,
and the launch must report DONE or HELD.

This ticket's own session can die the same way. While its relais run is
open, it never ends its turn. A Bash call stops at about 10 minutes, so it
waits in successive foreground calls (`relais status <run>` until the
outcome) rather than one long one.

## Resolution

gist: the launch brief now tells a ticket session that its turn ending kills its relais runs, and to wait in foreground `sleep 60; relais status <run>` calls (status does not block) until a terminal state, reporting `HELD` on a non-accepted end.

Merged in #857 (plan `docs/plans/2026-12-11-launch-brief-waits-for-run.md`); a test pins the brief's text and its last line. A prompt-level mitigation, not a guarantee. The live check is still owed: relaunch f82 and confirm its run does not end `driver_gone` and the launch reports DONE or HELD; if `driver_gone` recurs, the next step is a launcher-side hold (keep the session alive while a run is open).
