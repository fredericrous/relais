+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repairs_main = true
repos = ["relais"]
+++
# repair red main: test (ubuntu-latest) since 7b25daa7f

## Question

Main CI is red on repository relais (remote greenharness/greenlift) since
7b25daa7f. Red job: `test (ubuntu-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52876815987 (sha 7b25daa7f1).
Find why the job fails on Ubuntu and repair it so main goes green.

## Look at

- `gh run view 52876815987 --log-failed` for the failing step of `test (ubuntu-latest)`.
- The changes merged at 7b25daa7f and after, for Linux-specific behaviour or flaky tests.

## Answer looks like

A merged PR after which `test (ubuntu-latest)` on main reads `conclusion: success`
explicitly, or a ticket naming the cause if it cannot be fixed here.

## Resolution

gist: two launches of one ticket within a second were ordered by random session id, so the older could read as the newest; launch records now hold milliseconds. The tests' shell scripts no longer fail with "Text file busy".

Six failing main runs were read. They have two failures:

- `a_spent_run_restarts_on_its_branch_ahead_of_the_factory_and_is_judged_when_held_again`
  (52876815987, 52887543773, 52890481938, 52891400086). Two causes give this
  same failure. The test helper did not wait for the restarted session, fixed
  in #1796, after which main went green. The drive itself could also read the
  ticket's older launch as its newest when both fell in one second. With #1796
  in place and both launches forced to share a second, the test still failed
  6 of 10 runs; with the milliseconds it failed 0 of 10.
- `ci_gh`'s tests (52883658109, 52888897233): "gh could not start: Text file
  busy". They write a `gh` script and run it while a sibling test's forked child
  still holds its write handle. `test_support::shell_script` now runs each
  script once, waiting out the busy handle, before the test uses it.

Plan: `docs/plans/2026-12-31-newest-launch-within-one-second.md`.
