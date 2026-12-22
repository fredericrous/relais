+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# main's Windows check and the cli-probe gate confirm the reap fix

## Question

Filed from [t50](t50-reap-reports-skipped-launches-timeout.md)'s Resolution.
[PR #1250](https://github.com/fredericrous/relais/pull/1250) fixed a
Windows-only test failure that had kept main red since #1241. Its checks ran
no Windows job, so the Windows test is not yet confirmed. Also, the
`greenspotter-cli-probe` gate was deferred to CI on the #1241 and #1248
lands, because the host was busy. Read main's Windows check and the CI
outcome of the `greenspotter-cli-probe` gate for those merges. Report each
conclusion explicitly.

## Look at

- `gh run list --branch main --limit 10` against the relais repository, and
  the Windows job of the run after `c4ac7e8e4`.
- The CI runs for #1241 and #1248, for the `greenspotter-cli-probe` gate.

## Answer looks like

A Resolution quoting the Windows job's `conclusion` on main after
`c4ac7e8e4`, and the `greenspotter-cli-probe` conclusion for #1241 and #1248.
If either is failure, the Resolution names it and files a fix ticket.
