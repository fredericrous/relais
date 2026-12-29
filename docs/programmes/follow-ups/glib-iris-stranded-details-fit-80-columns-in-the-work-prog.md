+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# stranded details fit 80 columns in the work-programme rules

## Question

`features/work-programme-tickets.md` has no rule for the text listing of
`relais programme stranded`. Add one: each detail line of a branch's listing
fits 80 columns, continuation lines are indented six spaces, the branch line
itself is not wrapped, and `--json` is unchanged and keeps each reason whole.
Source: giant-chapel (closed, greenlift PR #1618).

## Look at

- `features/work-programme-tickets.md`: the stranded rules, to find where the
  listing rule belongs beside them.
- `docs/programmes/fleet-orchestrator/giant-chapel-the-stranded-listing-wraps-at-80-columns.md`:
  its Resolution holds the decisions to state (wrap reuse, wide characters,
  branch lines not wrapped).

## Answer looks like

- `features/work-programme-tickets.md` holds one rule that states the 80-column
  detail lines, the six-space indent, the unwrapped branch line and the
  unchanged `--json`, each matching the Resolution above.
- `relais programme check docs/programmes/follow-ups` exits 0.
