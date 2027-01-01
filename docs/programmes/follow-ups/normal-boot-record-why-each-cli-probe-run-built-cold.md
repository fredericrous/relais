+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# record why each cli-probe run built cold

## Question

Record, for each `cli-probe` run, whether it reused the worktree's build or
built from cold, and why it built cold: the tree was dirty, the build was of
another tree, the tree was never built, or it waited on cargo.
`scripts/cli-probe-build.sh` already prints the reason, but greenspotter shows
it only when the build fails. Then count the causes behind the runs that hold
their slot 30 s or more: 280 of 568 (49%) in the week after #1388
(sage-lion, PR #1870).

## Look at

`scripts/cli-probe-build.sh`, `waits.jsonl`,
[sage-lion](sage-lion-compare-cli-probe-hold-times-after-the-build-reu.md).

## Answer looks like

Each run's reuse or cold-build cause recorded where it can be counted, and a
short table of the causes behind the runs of 30 s or more.
