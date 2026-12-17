+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# An inspect run repairs after it already reported

## Question

Run `run-662cf913e8538-f761` was `kind: inspect` with an empty write scope. Its
first attempt delivered the complete report (decisions bounded-waits t01). The
run then went `verifying -> candidate_identical_to_base -> behavioral_failure ->
repairing`, and the repair attempt ended `blocked (env_missing)` on an amont
check naming a commit absent from its worktree. The plugin reported the run as
blocked, so the report looked lost. Should an inspect run with no candidate
end on its report (accepted), skipping the repository's checks and any repair?

## Look at

- `~/.local/state/relais/runs/run-662cf913e8538-f761/` (`events.jsonl`, `attempt-1-result.txt`, `logs/`); `relais explain run-662cf913e8538-f761`
- the sibling inspect run `run-662cf91822f83-101da`, same day, which ended accepted
- where the runner handles `candidate_identical_to_base` for `kind: inspect`

## Answer looks like

The transition that sends an identical-to-base inspect candidate to repair,
named in code, and either a fix (an inspect run with no candidate ends on its
report) with a test, or a reason it must verify.
