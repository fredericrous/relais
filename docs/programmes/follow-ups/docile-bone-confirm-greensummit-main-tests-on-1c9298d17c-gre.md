+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit main-tests on 1c9298d17c (greenlift PR #1911 merge)

## Question

Filed from the answer of [tender-beam](../fleet-orchestrator/tender-beam-the-dry-run-salvage-test-asserts-the-claim-of-t1.md)
(greenlift PR #1911, merged as 1c9298d17c). Its answer read `greensummit/push-gate`
as success on the merged head and did not check `greensummit/main-tests` on the
merge commit. Read that run's conclusion on greenlift commit 1c9298d17c and record it.

## Look at

- The `greensummit/main-tests` run for greenlift commit 1c9298d17c (`gh run list`
  filtered to that head sha). Read its `conclusion` explicitly.

## Answer looks like

The `main-tests` conclusion on 1c9298d17c: `success`, or the failing job named with
the cause from its log.
