+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# greencrag and greentopo first Release runs use greenlift rerun

## Question

Filed from the answer of [sharp-hazel](../relais-modularise/sharp-hazel-consumers-repoint-uses-lines-to-greenharness-gre.md) (greenlift#1596). greencrag and greentopo start `Rerun unstarted jobs` only on `Release`, so their repointed `rerun-unstarted.yaml@main` line has not run yet. Confirm that the first `Release` run of each one calls `greenharness/greenlift/.github/workflows/rerun-unstarted.yaml` through `referenced_workflows`, and that it does not end in a startup failure. If a run fails at startup, report the run and its log line; do not edit either repository from this ticket.

## Look at

- The sharp-hazel Resolution: greenlift's main carries the target file, and the other 10 repositories' reruns already ran through it.

## Answer looks like

- The first `Release` run of greencrag and of greentopo after 2026-12-29 shows `referenced_workflows` with `greenharness/greenlift`, and its `Rerun unstarted jobs` job ends `success` or `skipped`.
- If no `Release` has run since the merge, the ticket waits for one, and its answer says so.
