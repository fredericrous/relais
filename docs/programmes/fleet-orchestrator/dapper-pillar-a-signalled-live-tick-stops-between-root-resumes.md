+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: not checked live: the installed relais (0.125.0+fabric.1) predates the fix and no launchd tick job is loaded on this Mac.

Checked on 2026-12-30, on this Mac. The ticket says to stop when the installed
build predates the fix, and it does:

- `/usr/local/bin/relais --version` prints `relais 0.125.0+fabric.1`. The fix
  (9e4a346f81, merged in PR #1621 as bb531b9840 on 2026-12-29) is not an
  ancestor of `v0.125.0`, and `git tag --contains 9e4a346f81` lists no tag: the
  newest tag, `v0.129.0`, was cut before it. The binary does not hold the fix's
  closing line ("the next tick takes what the watch did not start";
  `strings` counts 0).
- No relais launchd job is loaded: `~/Library/LaunchAgents` holds none, and
  `launchctl list` names none. `~/.local/state/relais/watch/last-tick` is
  empty and `actions.log` ends on 2026-12-28T22:59:21Z.

The live check needs a release that carries 9e4a346f81, installed, and the
watcher job loaded (`relais install --watcher --write`); then a signal sent to
a running `programme tick` during its root resumes, and the line above read
in the job's log.

