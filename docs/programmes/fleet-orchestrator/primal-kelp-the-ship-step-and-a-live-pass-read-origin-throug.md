+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the ship step and a live pass read origin through the cancellable runner

## Question

Three reads still use the non-cancellable runner and wait out their time limits on a Ctrl-C: the ship step's `Forge::open` (`git remote get-url origin`, then the pull request read, `drive/ship.rs:216`), a live pass's `fetch origin`, and a live pass's `ls-remote origin`. Move them to the cancellable runner and test each with a signal (found by elated-stream, PR #1657).

## Handoff

2026-12-30: held because relais run `run-663d5bdce21b5-10474` ended
`budget_exhausted` (its hour ran out in the full suite on a busy host; no check
was red). Its candidate is committed on this branch, and the Resolution below
is ready.

- Done: the plan and its panel, the code, the targeted tests and the mutations
  (the plan's Outcome).
- The implementation review and its four profiles ran once; their findings are
  fixed or named in the plan.
- Next, in order: rebase on `origin/main`; `make check` (the full suite has not
  finished once on this tree); a Delta of the reviews; set the plan `done`, set
  this ticket `closed` and remove this section; `amont land`, open the pull
  request, merge on green.

## Resolution

gist: a signal now ends every read of origin a live pass makes, and the step waits for the next pass instead of counting as failed.

- `Runner` (`programme/reap.rs`) gains `read`, for a command that changes
  nothing but remote-tracking refs. A deferred SIGINT or SIGTERM ends it (SIGTERM
  to git's group, SIGKILL 1 s later, so git removes its own locks) and it
  answers `Interrupted`, apart from a failure. Commands that change something
  (`greengate land` and `ship`, `gh pr create`, `gh run rerun`, a rebase) still
  run to their end.
- Moved to it: the ship step's `Forge::open` and pull request read (`gh` and
  Forgejo's `curl`); the closed-ticket reap's `fetch origin` and the lossless
  one's; the `ls-remote origin` that proves a push; and the stranded pass's base
  fetch, head and merge-line `ls-remote`, `Forge::open` and `gh run list`.
- A cut read is never recorded as a failure: no `HELD`, no `push_failed`, no
  failure marker, no failed attempt in `stranded.json`. The drive also stops
  right after a cut reap instead of going on to measure worktrees.
- Tested with a signal to the process's pid alone while a fake `git`, `gh` or
  `curl` hangs: six cases in `programme_drive.rs`, three in
  `programme_stranded.rs`. Each exits 130 or 143 within 5 s with nothing left
  running, and each fails when `Real::read` is put back to the old runner.
- Not covered: `programme reap` run by hand defers no signal, so a Ctrl-C there
  ends it at once and can leave its `git` running.
