+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# confirm greensummit main-tests on 7057a1be4e

## Question

Filed from the leftovers of [plucky-jar](../fleet-orchestrator/plucky-jar-reap-path-prints-escape-control-characters.md) (greenlift PR #1905, merged as 7057a1be4e). Its session ran 141 reap, say and load tests on the merged head, but the full suite did not run before the merge, because this repository's `rnd` mode leaves it to main, and `greensummit/main-tests` was not waited on for 7057a1be4e. Confirm that the `greensummit/main-tests` run on 7057a1be4e passes, or name the failing job.

## Look at

- The `greensummit/main-tests` status on greenlift main at 7057a1be4e (`gh api repos/greenharness/greenlift/commits/7057a1be4e/statuses` or the Actions run for that commit).
- If it failed: the job's log, and whether the failure is in the reap, say or load code the change touched.

## Answer looks like

A reading of the `greensummit/main-tests` status for 7057a1be4e, with its conclusion read explicitly (success, failure or cancelled). On a failure, the failing test and whether the change caused it, and a new ticket if it did.
