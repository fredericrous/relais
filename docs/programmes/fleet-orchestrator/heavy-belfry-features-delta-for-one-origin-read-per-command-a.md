+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# features delta for one origin read per command and the origin reads stopped line

## Question

`features/work-programme-tickets.md` has no delta yet for: each checkout's origin read is
asked once per command, all such reads share one 30 s wall, and `drive` prints the
`origin reads stopped at their 30 s wall in sum` line on every way out. Write the delta
for that feature file so its scenarios match the shipped behaviour in fresh-apple.

## Look at

- `features/work-programme-tickets.md` in greenlift.
- fresh-apple's Resolution (What changed: one answer per checkout, one 30 s wall in sum,
  one line on stderr).
- `crates/greenlift-programme/src/programme/drive.rs`: the printed line.

## Answer looks like

A merged greenlift change that adds the delta scenarios to the feature file, each one
matching a test that already passes.
