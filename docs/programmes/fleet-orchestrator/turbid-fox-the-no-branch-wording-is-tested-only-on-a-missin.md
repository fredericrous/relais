+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the no-branch wording is tested only on a missing prog ref, not a detached HEAD

## Question

The refused-report wording "this checkout holds no local branch for it, so
nothing is left unpushed here" is inferred only from the missing
`prog/<slug>/<id>` ref. Commits on a detached HEAD, or on a branch with another
name, would make that sentence false. Does the refused report need a check for
unpushed commits, or a test that pins this case?

## Look at

- greenlift `crates/greenlift/src/cli/programme/drive/fleet.rs`: `say_refused`
  and `Pass::holds_local_branch`.
- The test `a_refused_report_names_the_local_branch_only_when_the_checkout_holds_it`.

## Answer looks like

A test holds that a refused report in a checkout on a detached HEAD, or on a
branch not named `prog/<slug>/<id>` with unpushed commits, does not say nothing
is left unpushed. Either the wording is fixed to match, or the check is changed
and the test passes; merged on green.
