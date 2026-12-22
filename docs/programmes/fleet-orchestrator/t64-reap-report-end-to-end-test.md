+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The reap report has an end-to-end test with a fake probe

## Question

Filed from [t50](t50-reap-reports-skipped-launches-timeout.md)'s Resolution.
[PR #1241](https://github.com/fredericrous/relais/pull/1241) tests the
timed-out and failed probe endings and the `kept_unprobed` path, but not the
`reap_with` loop. Add a fake-probe end-to-end test of `reap_collect` through
`print_report` and `log_reap`. It must cover two things: a dry run and a
real run list the same kept worktrees for a map whose probe timed out, and
that map reaches `reap.log` with its `launches timed out` gate. Also record
one live run: `relais programme reap agents-many-nodes --dry-run` should now
list the map's closed worktrees as kept, not print `0 kept`.

## Look at

- `crates/relais/src/programme/reap.rs`: `reap_collect` and `reap_with`.
- `crates/relais/src/cli/programme/reap.rs`: `print_report` and `log_reap`.
- The existing `skipped_map` fake-git-runner test, as the fixture to extend.
- The t50 Resolution, "Not tested" line.

## Answer looks like

A merged test that fails on the pre-#1241 skip behaviour and passes on main.
A Resolution quoting the live dry-run output for `agents-many-nodes`, with
the kept lines and the `launches timed out` gate, or a filed defect when it
still prints `0 kept`.
