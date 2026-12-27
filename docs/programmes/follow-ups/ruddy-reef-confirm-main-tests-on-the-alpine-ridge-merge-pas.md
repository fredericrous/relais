+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Confirm main-tests on the alpine-ridge merge passes

## Question

PR #1528 (merged as 3194d56d8a) merged while no `main-tests` status had posted
on main, so its unit tests for the drive were run locally only, with `rnd`
mode skipping `cargo test` in the gates. Check that the `main-tests` workflow
for 3194d56d8a on main completes successfully, and file a follow-up if it
fails.

## Look at

- `gh run list --repo greenharness/greenlift --branch main --limit 20` for the
  `main-tests` workflow on `3194d56d8a`.

## Answer looks like

The `main-tests` run for 3194d56d8a reads `conclusion: success` explicitly, or a
ticket names the failing job and its sha.
