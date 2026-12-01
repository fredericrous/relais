+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t20-programme-watch", "t11-driver-clears-anywhere"]
repos = ["relais"]
+++
# A watcher job resumes a dead driver

## Question

Can a launchd job run `relais programme watch --end-dead` every 60 s and resume a dead driver with `claude -p --resume <uuid>`, at most once per 10 minutes (t17)?

## Look at

- t17's Resolution; `relais install` for where a plist would be installed; t11 for how a resumed driver adopts running sessions.

## Answer looks like

A plist installed by `relais install`, one log line per action, and one live proof: a killed driver resumed within 2 minutes.
