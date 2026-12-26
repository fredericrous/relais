+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# main-tests names a cancelled leg instead of no status computed

## Question

Filed from [noble-dingo](../fleet-orchestrator/noble-dingo-reap-all-exit-code-has-no-test-for-a-failed-list.md)'s
answer. Main's run 51941504590 (`4f3f07e7`) posted `greensummit/main-tests`
as `no status computed (join failure)`. In that run `test (macos-15-intel)`
was cancelled and `test (ubuntu-latest)` failed, so the status named neither
the failed test (`a_released_parked_ticket_starts_on_its_due_date_not_before`,
already ticket `hushy-mural`) nor the cancelled leg. Why did `join.py` fail
there, and how should the status read when one leg is cancelled and another
fails: the failed test labelled, with the cancelled leg named?

Inbox line, as written: `2026-12-26 904ea633 no status computed (join failure)`

## Look at

- `.github/actions/main-tests/action.yaml`: the `join` step and the final
  `greensummit/main-tests` step that writes `no status computed (…)`.
- `.github/actions/main-tests/join.py` and `scripts/test_ci_main_tests.py`.
- The log of run 51941504590 (`gh run view 51941504590 --log`).

## Answer looks like

A test in `scripts/test_ci_main_tests.py` where one leg is cancelled and
another fails, and the status then labels the failed test and names the
cancelled leg instead of `no status computed`; or a Resolution saying why a
join failure is the right status there.

## Resolution
