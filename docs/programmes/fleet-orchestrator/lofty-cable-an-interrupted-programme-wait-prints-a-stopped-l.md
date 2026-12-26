+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# An interrupted programme wait prints a stopped line

## Question

Filed from the leftovers of [t60](t60-pass-loads-the-map-once.md)'s session (PR #1434). `relais programme wait` interrupted during its load prints no `stopped`
line and no JSON, unlike an interruption later in the wait.

## Look at

- The `wait` command and its load path; `signalled_or`.

## Answer looks like

A merged change with a test: a signal during the load prints the same
`stopped` line (and JSON with `--json`) as one during the wait.
