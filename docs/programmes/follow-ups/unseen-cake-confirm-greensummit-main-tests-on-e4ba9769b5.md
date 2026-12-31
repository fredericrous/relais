+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit main-tests on e4ba9769b5

## Question


Filed from the answer of [keen-silo](../fleet-orchestrator/keen-silo-programme-load-and-stranded-git-calls-sigkilled.md) (greenlift PR #1858, merged as e4ba9769b5). The full-suite run on the merge commit had not reported when the session merged.

## Look at

- The greenlift `main` CI run on e4ba9769b5 and the `greensummit/main-tests` status: read each job's `conclusion`.

## Answer looks like

Each job of the `main` run on e4ba9769b5 reads success. A failure is named with its job and test, and filed in the follow-ups map.
