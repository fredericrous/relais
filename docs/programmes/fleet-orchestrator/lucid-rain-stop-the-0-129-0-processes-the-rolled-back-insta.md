+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# stop the 0.129.0 processes the rolled-back install left running

## Question


The install of v0.129.0 (fluent-ferry) was rolled back on 2026-12-29, but processes it started still run
the 0.129.0 image: a `relais coordinator daemon` (pid 78249, holds `~/.local/state/greenlift/greenlift.sock`)
and a `relais programme stranded --from-tick` pass (pid 81791). The pass reads the greenlift state, which
holds no claims, so it can take a live session's branch for stranded and try to push it.

## Look at

- `lsof -p <pid>`: a 0.129.0 process has a text file of 17610960 bytes and open files under
  `~/.local/state/greenlift`. Check this before stopping any pid; the pids above may be reused.
- `~/.local/state/greenlift/orchestrator/stranded.log`, for what the pass already tried.

## Answer looks like

No process runs the 0.129.0 image, the 0.125.0 coordinator and tick are untouched, and the Resolution
says whether the 0.129.0 pass pushed or merged anything.
