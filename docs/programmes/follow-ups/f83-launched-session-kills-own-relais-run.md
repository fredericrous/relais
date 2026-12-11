+++
type = "task"
mode = "afk"
status = "open"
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

Seen on 2026-12-11:
- f82, twice. Runs `run-6625c6c2f48aa-f8a2` (`driver_gone`, pid 63650) and
  `run-6625c7218e908-2073`, in `relais-wt-f82-merge-commit`. Sessions
  df520b35 and e383c441 each ended on "I'm waiting for its outcome". Only
  the plan commit was left.
- f80, run `run-6625b0e0c86aa-12750`, interrupted the same way. That
  session then did the work itself and closed (#851).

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

A merged fix, and one launched code ticket that routes through relais and
reaches DONE or HELD, not "ended without a report". Run this ticket's own
relais work in the foreground, with a long Bash timeout. Its session can
die the same way.
