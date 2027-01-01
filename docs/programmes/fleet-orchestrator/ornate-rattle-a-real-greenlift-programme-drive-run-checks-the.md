+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a real greenlift programme drive run checks the refused-report wording

## Question

The steely-cocoon fix (greenlift PR #1894) is covered by unit tests only. Does a
real `greenlift programme drive` pass print each of the three refused-report
wordings (branch present, branch absent, checkout unread) as the fix states?

## Look at

- The unit test `a_refused_report_names_the_local_branch_only_when_the_checkout_holds_it`.
- Run `greenlift programme drive <slug> --dry-run` on a map with a refused
  report, as the drive's own dry run does; a dry run says the refused line each time.

## Answer looks like

The Resolution quotes the refused-report line of each of the three cases from a
real run, with the command and its time, and names any case that does not print
its wording.
