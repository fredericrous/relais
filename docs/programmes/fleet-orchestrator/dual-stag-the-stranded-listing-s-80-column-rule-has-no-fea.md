+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The stranded listing's 80-column rule has no feature file rule

## Question

`relais programme stranded` now wraps each branch's reasons within 80 columns,
with continuation lines indented six spaces (giant-chapel, PR #1618). The
feature file `features/work-programme-tickets.md` says nothing about this.
Add one rule: stranded details fit 80 columns, and `--json` keeps each reason
unbroken.

## Look at

- `features/work-programme-tickets.md` (the stranded section, and how its
  existing rules are worded).
- The text renderer of `relais programme stranded` and its `--json` output, as
  merged in PR #1618.

## Answer looks like

- `features/work-programme-tickets.md` has one rule stating that the detail
  lines under a branch fit 80 columns with a six-space continuation indent, that
  the branch line stays whole, and that `--json` is unchanged.
- The greencrag feature check for the repository still exits as it did before
  the edit (warnings already present in that file are not this ticket's).
