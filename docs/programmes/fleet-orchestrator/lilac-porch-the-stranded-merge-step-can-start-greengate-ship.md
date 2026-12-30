+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the stranded merge step can start greengate ship after a late signal

## Question

Found by primal-kelp (greenlift PR #1721). If a SIGINT or SIGTERM arrives after the stranded pass's merge step has finished its origin reads, it still starts `greengate ship`, which runs to its end. The drive's ship step re-checks the deferred signal before it ships; make the stranded merge step do the same, and test it with a signal delivered between the reads and the ship.

## Look at

- the stranded pass merge step (programme/stranded), drive/ship.rs (its signal re-check), tests/programme_stranded.rs; greenlift PR #1721

## Answer looks like

A test signals the pass after its reads succeed and asserts no `greengate ship` is started; `programme_stranded` passes.
