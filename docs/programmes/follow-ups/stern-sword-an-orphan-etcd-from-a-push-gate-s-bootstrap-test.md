+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# An orphan etcd from a push gate's bootstrap tests survives the sweep

## Question

The sweep that ran during wooden-sled (PR #1521) reported an orphan `etcd`
process, pid 49443, left by a push gate's `pkg/bootstrap` tests in a
temporary directory. It is not from that ticket. Find which repository's push
gate started it, why its test left the process running, and make the
teardown kill it, so the sweep finds nothing to report.

## Look at

- The process itself, read-only: `ps -o pid,ppid,etime,command -p 49443`, and
  whether it still exists. Do not kill it from the ticket until its owner is
  known.
- `pkg/bootstrap` tests in the repository the process came from (search the
  repositories under `~/Developer` that have a `pkg/bootstrap` directory and
  an etcd test helper; the process's working directory names the temp path).
- The sweep's orphan check in relais (`grep -rn "orphan" crates/ --include=*.rs`)
  for how it reports an etcd it did not start.

## Answer looks like

The owning repository and test, the cause (a test helper that starts etcd and
does not stop it on failure or on `t.Cleanup`), and a fix in that repository's
test teardown, with a test that the process is gone after the test returns.
If the owner is not a relais repository, the fix goes in that repository's
follow-ups map as a ticket filed there, and this ticket closes with that
ticket's id in its Resolution.
