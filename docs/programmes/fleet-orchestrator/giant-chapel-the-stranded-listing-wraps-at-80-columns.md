+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The stranded listing wraps at 80 columns

## Question

The detail lines of `relais programme stranded`'s listing are not wrapped
at 80 columns. Filed from lemon-cave's closing answer (PR #1399).

## Look at

- The text renderer of `programme stranded` and how other `programme`
  listings wrap their detail lines.

## Answer looks like

- Every detail line fits 80 columns, continuation lines indented.
- A snapshot test at 80 columns; `--json` unchanged.
