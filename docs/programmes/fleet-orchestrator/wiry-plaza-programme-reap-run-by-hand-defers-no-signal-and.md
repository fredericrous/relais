+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# programme reap run by hand defers no signal and can leave its git running

## Question

Left uncovered in primal-kelp's Resolution (greenlift PR #1721). `relais programme reap` run by hand installs no deferred signal handler, so a Ctrl-C ends it at once and can leave its `fetch origin` git running (and its locks held). Give the hand-run reap the same deferral the drive has, so its reads go through `Runner::read` and stop git cleanly, and test it with a signal while a fake `git` hangs.

## Look at

- the programme reap subcommand, Runner::read in programme/reap.rs, tests/programme_drive.rs; greenlift PR #1721

## Answer looks like

A test signals a hand-run `programme reap` during a hung fetch; it exits 130 or 143 within 5 s with nothing left running.

## Resolution

gist: a hand-run `programme reap` defers SIGINT and SIGTERM, stops its git and starts no removal after one

`programme reap` now defers both signals as the drive does. A signal during a
fetch ends `git`, keeps the worktrees not yet judged and exits 130 or 143 with
one "partial report" line. No removal is committed after a signal; one already
journaled is finished, in the drive's reap too. `--all` stops at the map under
way. Tests in `crates/greenlift/tests/programme_drive.rs` (`hand_run`) and
`programme/reap.rs`. Plan:
[2026-12-30-reap-by-hand-defers-signals](../../plans/2026-12-30-reap-by-hand-defers-signals.md).
