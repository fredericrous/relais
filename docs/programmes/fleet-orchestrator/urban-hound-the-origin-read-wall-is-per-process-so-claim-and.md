+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the origin-read wall is per process, so claim and launch each get their own 30 s

## Question

The 30 s wall on `git remote get-url origin` reads (fresh-apple, PR #1614) is kept per
process. A `drive` starts `claim` and `launch` child processes, and each gets its own 30 s
wall, so a round with hung checkouts can still spend 30 s per child. Should the wall reach
the children (for example through an environment deadline or a shared file), and if so
what does a child do past it?

## Look at

- `crates/greenlift-programme/src/programme/load/origins.rs`: the wall and its single-flight
  cache, per process.
- The `claim` and `launch` spawn sites in `drive.rs`.
- Resolution of fresh-apple: "Not covered: the wall is per process".

## Answer looks like

A merged change, or a recorded decision not to extend the wall, with a test that a drive
with hung checkouts bounds the total of origin reads across its child processes.
