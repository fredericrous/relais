+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a closed terminal during a hung read leaves no git running (SIGHUP)

## Question

Closing the terminal during a hung read probably leaves git running: the drive's signal handling covers only SIGINT and SIGTERM, not SIGHUP. This predates elated-stream (PR #1657). Confirm with a test (SIGHUP to the drive while a fake git hangs) and handle it like SIGINT.
