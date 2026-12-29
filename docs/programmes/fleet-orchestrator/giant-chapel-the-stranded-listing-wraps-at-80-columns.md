+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the reasons `programme stranded` lists under a branch wrap within 80 columns, later lines indented six spaces; `--json` is unchanged.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/giant-chapel-the-stranded-listing-wraps-at-80-columns.md

The listing uses the `wrap` that `greenlift-map` already had. A word longer than
a line, such as a path, is broken so that every detail line fits. The branch line
itself is not wrapped: a branch name stays whole. The plan is
[Stranded details wrap](../../plans/2026-12-29-stranded-details-wrap.md).
