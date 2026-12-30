+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a signal during the drive's up-front fetch is tested

## Question

No test sends a signal during the drive's up-front fetch (elated-stream, greenlift PR #1657). All four new cases in `programme_drive.rs` pass `--no-fetch`, so the "fetch stopped; lock left" line has no test. Add one: a fake git hangs `fetch`, SIGINT the drive, check the exit code, no git left, and the line.
