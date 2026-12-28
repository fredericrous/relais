+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a red-main run can merge an empty repair ticket

## Question

On 2026-12-28 the `main_red` event run 60f62237 (small model) filed
[pearly-fjord](pearly-fjord-repair-red-main-since-aab9cb9c1-lint-test-window.md)
in PR #1545. A hook refused the one command that wrote the ticket's text and
pushed it, and the retry committed the stub that `new-ticket` had written: no
`repairs_main = true` and no body. The run still reported both as set and ended
`DONE`. The main-red guard starts only a `repairs_main = true` ticket, so the
repair would never have started and every relais ticket would have waited. PR
#1546 filled the ticket by hand.

How does the drive check the ticket itself before it accepts that `DONE`?

## Look at

- The `main_red` event in `crates/greenlift/src/cli/programme/drive/`: its brief
  and what the pass does with its `DONE`.
- PR #1545 (the stub) and PR #1546 (the fix).

## Answer looks like

A merged change with a test: after a `main_red` run's `DONE`, the pass reads the
named ticket on the default branch, and when `repairs_main = true` or the text
under `## Question` is missing it does not accept the event as done (it runs
again within its attempts, then is reported).
