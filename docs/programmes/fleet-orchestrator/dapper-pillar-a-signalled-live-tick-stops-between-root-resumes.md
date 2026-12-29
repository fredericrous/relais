+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a signalled live tick stops between root resumes on launchd

## Question

Filed from the leftovers of [huge-pond](huge-pond-the-root-resume-loop-stops-on-a-signal.md)'s session (greenlift PR #1621, merged). The fix is merged, but the session did not see a signalled tick stop between root resumes on the live launchd job. Check it on this Mac: a signal to a running `programme tick` stops it before the next root resume, and the log says the next tick takes the rest.

## Look at

- The launchd job (`relais install --watcher --write`) and its log.
- The installed relais build: it must carry the fix, otherwise the check proves nothing.

## Answer looks like

A log line from a live tick that a signal stopped between root resumes, with the build version it ran on. If the installed build predates the fix, say so and stop.
