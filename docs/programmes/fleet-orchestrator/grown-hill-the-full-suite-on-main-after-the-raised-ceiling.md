+++
type = "task"
mode = "afk"
status = "open"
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
