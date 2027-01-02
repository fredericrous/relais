+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a branch whose ref file cannot be read is reported as absent

## Question

`Pass::holds_local_branch` (greenlift
`crates/greenlift/src/cli/programme/drive/fleet.rs:1128`) reads exit 1 from
`git rev-parse --verify -q` as "branch absent". Git also exits 1 when the ref
file cannot be read, or when it holds garbage. In those cases the refused report
says `this checkout holds no local branch for it, so nothing is left unpushed
here` about a branch that exists. The steely-cocoon fix says a checkout it
cannot read is never reported as holding nothing. How should the probe tell an
absent branch from an unreadable one, so the report says the checkout is unread?

## Look at

- `Pass::holds_local_branch` and `say_refused` in `drive/fleet.rs`.
- ornate-rattle's Resolution: a real `greenlift programme drive p --dir .
  --dry-run` with `refs/heads/prog/p/t01-scratch` at mode 000 printed the
  no-branch line. The garbage-ref case was checked with `git rev-parse` alone.
- The test `a_refused_report_names_the_local_branch_only_when_the_checkout_holds_it`.

## Answer looks like

A test holds that an unreadable ref file, and one that holds garbage, give the
"checkout unread" wording rather than the no-branch one. The probe is changed
and the test passes, merged on green.
