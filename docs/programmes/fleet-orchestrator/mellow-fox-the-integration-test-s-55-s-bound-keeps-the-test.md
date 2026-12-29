+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the origin-wall integration test asserts no duration; five loaded runs pass.

decided-by: agent (ADR-0080). The 55 s assertion is removed rather than widened:
twice the 33-36 s run is over the 60 s two unshared walls would take, so a
load-safe bound proved nothing. The call log (each hung checkout asked once), the
exact `origin reads stopped` line and the unit test
`a_checkout_unseen_once_the_wall_is_spent_is_not_started` stay. Five runs with a
`yes` load on every core of the Mac passed (35-36 s each, load up to 36).
No test pins that a read gets exactly the remainder of the wall in the drive; the
dropped bound did not either.

Plan: `docs/plans/2026-12-29-origin-test-drops-wall-clock.md`.
