+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a Ctrl-C during a drive with a hung origin read exits promptly and leaves no git process

## Question

No one has yet pressed Ctrl-C during a drive while an origin read hangs. Confirm that the
drive exits promptly and leaves no `git` process behind. A machine can do this: run the
drive against a fake `git` that hangs on a checkout, send SIGINT to the drive, then check
its exit time and that no child `git` process remains.

## Look at

- The integration test's fake `git` for origin reads in greenlift.
- `crates/greenlift-programme/src/programme/load/origins.rs`: the reads and their child
  processes.

## Answer looks like

A recorded run, or a test, showing the drive exits within a few seconds of SIGINT and no
`git` child survives, with the result in the Resolution.

## Resolution

gist: a Ctrl-C during a hung origin read did not end the drive; now it exits 130 within 0.1 s with no git left.

Tested, not assumed: `programme_drive.rs` runs the drive against a fake `git` that
hangs `remote get-url origin` in one checkout, sends SIGINT (or SIGTERM) to the
drive's pid alone, and checks the exit and the hung git's pid and group.

- On main before this change, a real `drive --all` was still running 10 s after
  SIGINT, and so was the hung git. The first origin read of a drive is the
  checkouts' listing (`Cloner::sync` -> `Repos::refresh` -> `origin_of`), which
  ran on `reap::Real`, with no cancel flag: the drive waited out the 20 s wall
  per hung checkout. A terminal's Ctrl-C never reaches git, which runs in its
  own process group.
- A dry run skips the listing and hangs in the `held_on` resolution of
  `load/origins.rs`, which does cancel, but a dry run deferred no signal before
  `targets`: Ctrl-C killed it in 30 ms and left the hung git running.
- Fixed here: the listing reads through `reap::RealProbes`, `refresh` stops and
  writes nothing once a signal is pending, `sync` returns, and `drive_under`
  defers signals before `targets` in every mode, and a fetch a signal ended
  is not reported as failed. All four cases (listing with SIGINT, with `h1`
  read last or not, and dry-run resolution with SIGINT and SIGTERM) exit 130 or 143
  within 0.1 s, print `greenlift: interrupted; nothing more was started`, and
  leave no git.
- Still waiting out their walls on a signal, not covered here: a live pass's
  `fetch origin` and `ls-remote origin`, and the ship step's `Forge::open`
  (`remote get-url origin`, then the pull request read), which run on
  `reap::Real`.
