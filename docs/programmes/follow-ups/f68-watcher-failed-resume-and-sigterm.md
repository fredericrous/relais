+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Log a failed resume, and decide what a SIGTERM'd driver gets

## Question

Two gaps in the watcher (drive-only t22). A resume whose `.exit` file is non-zero is logged only as `resumed`; log it as `failed`. A driver closed with SIGTERM or SIGHUP (its terminal) runs SessionEnd, frees its claims and is never resumed: is that the wanted behaviour, or should such a driver be resumed too?

## Look at

- `relais programme watch --resume` in `crates/relais/src/` and t22's Resolution.
- `<state dir>/watch/resumed/` for the `.exit` files.

## Answer looks like

A merged change that logs a failed resume, and one line in the Resolution saying whether SIGTERM and SIGHUP drivers stay unresumed, with the reason.
