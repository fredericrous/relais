+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the integration test's 55 s bound keeps the test-load margin

## Question

The fresh-apple integration test bounds its `--dry-run` round at 55 s. The round takes 33 s,
and the bound has less margin than the test-load rule asks for (twice the slowest of 5
loaded runs). Either widen the bound to meet that rule, or drop the wall-clock check and
rely on the test's call log, which already proves each hung checkout is asked once. Pick
the option that keeps the test deterministic under load and say which one in the commit.

## Look at

- The integration test for the origin reads in greenlift (`tests/` with the fake `git`).
- The test-load rule in the repository's testing guidance.

## Answer looks like

A merged greenlift change where the integration test meets the test-load margin, or has
no wall-clock assertion, and passes five loaded runs in a row.
