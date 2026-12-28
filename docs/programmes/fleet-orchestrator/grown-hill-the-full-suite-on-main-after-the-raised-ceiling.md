+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the full suite on main after the raised-ceiling merge is green

## Question

PR #1538 merged to main at `87917a1e60` without its full suite finishing: two
earlier relais runs were cut short at the 30 minute limit, and no test of the
change had failed. The focused suites passed on the rebased code (46, 49 and 24
tests). Check whether the full suite passes on main at `87917a1e60`. If it
fails, name the failing test and file it as a red-main follow-up.

## Look at

- The CI runs on the default branch of greenharness/greenlift for commit
  `87917a1e60` (read the run's `conclusion` explicitly).
- The relais verify runs `run-6639c6202f098-84d9` and
  `run-6639da69f6325-cfa1`, which were cut short.

## Answer looks like

A recorded result for the main run at `87917a1e60`: its run id and its
`conclusion`. If green, the ticket closes with that result in its Resolution.
If red, the failing test and job are named in the Resolution, and a follow-up
ticket names them.

## Resolution

gist: main at `87917a1e60` is green: CI run 52157259033 has conclusion `success`, and every job in it passed, so no red-main follow-up is needed.

- Run: [52157259033](https://github.com/greenharness/greenlift/actions/runs/52157259033),
  workflow `CI`, event `push` on `main`, head
  `87917a1e6058e63edd6cc9ef237c8be9a3115749`, status `completed`,
  conclusion `success` (read from `gh run view --json conclusion`).
- All 14 jobs passed, `success` each: `test (ubuntu-latest)`,
  `test (macos-15-intel)`, `test (windows-latest)`, `main-tests`, `lint (fmt, clippy -D warnings)`,
  `msrv`, `plugin (validate, test)`, `programmes`, `make audit`, the three
  `sign attestations` jobs, `mode` and `which platforms this run tests`.
- The only other run on that commit, `Rerun unstarted jobs` (52158984429),
  was `skipped`: no job had gone unstarted.
- The cut-short relais verify runs, for the record: `run-6639c6202f098-84d9`
  ended `budget_exhausted` (2 attempts) and `run-6639da69f6325-cfa1` ended
  `cancelled` (1 attempt). Neither reported a failing test. The CI run above
  is the full suite they did not finish.
