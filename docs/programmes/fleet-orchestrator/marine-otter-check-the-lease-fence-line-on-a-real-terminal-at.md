+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# check the lease-fence line on a real terminal at 80 columns

## Question

From muddy-ermine (greenlift PR #1671): the lease-fence line
(`greenlift · lease not checked: <cause>; the tool call runs, the next one asks
again`) was checked only in the debug log. Check how it renders in an
interactive terminal at 80 columns with a long cause (for example a command's
own long stderr line), and whether it reads cleanly there.

## Look at

- `claude-plugin/hooks/lease-fence.ts` and the line it writes, as merged in
  greenlift PR #1671 (merge commit 333190b7bc).
- The width rule for drive output: the `features/work-programme-tickets.md`
  80-column rule.

## Answer looks like

A captured interactive-terminal view at 80 columns, with a long cause, showing
the line wrapped or cut readably; or a ticket that names the wrapping defect and
its reproduction.
