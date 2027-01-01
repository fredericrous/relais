+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the full greenlift test suite runs on main after PR 1894

## Question

The steely-cocoon session ran only `programme::drive` tests before the rebase
onto main and did not run the full suite on the rebased tree (merge commit
`ffb4a45a6b`). Is the full `cargo test -p greenlift` suite green on that commit?

## Look at

- The CI run on `ffb4a45a6b` for greenlift `main`, read by its `conclusion`.
- If CI is not run or not green, a worktree from `origin/main` and `cargo test -p greenlift` there.

## Answer looks like

The Resolution states the suite result on `ffb4a45a6b` with its source (a CI run
id or the local command). A red test is named, with its own follow-up ticket.
