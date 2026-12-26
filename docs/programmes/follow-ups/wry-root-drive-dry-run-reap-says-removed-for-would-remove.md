+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# drive dry-run reap says removed for would remove

## Question

Filed from the leftovers of
[t68](../fleet-orchestrator/t68-pass-reads-have-a-deadline.md)'s session
(PR #1415). A `relais programme drive <slug> --dry-run` prints
`lossless reap: 2 removed (13.8 GiB freed)` although it only listed
"would remove" lines, and the worktrees are still on disk afterwards. The
wording predates t68. Should a dry run's summary say what it would do
(`would remove 2 (13.8 GiB)`), so the line never claims a removal that did
not happen?

## Look at

- `crates/relais/src/cli/programme/drive/steps.rs`: `remove_lossless` and the
  summary line it prints.
- The reap's own dry-run wording in `crates/relais/src/cli/programme/reap.rs`,
  for a consistent phrase.

## Answer looks like

A merged change, with a test, where a dry-run drive's lossless-reap summary
says "would remove" and "would free", and a real run's wording is unchanged.
