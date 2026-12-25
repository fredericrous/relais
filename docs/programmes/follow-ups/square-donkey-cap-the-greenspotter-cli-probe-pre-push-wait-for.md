+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# Cap the greenspotter-cli-probe pre-push wait for a host slot

## Question

Filed from f192's final answer (PR #1292). The pre-push `greenspotter-cli-probe`
gate waited 1h46m for a host slot before its first passing rehearsal, well past
the 10 minutes `warnSlotWait` suggests, and several sessions queued on the same
probe. The gate's line is vendored from greenspotter's pack. Should relais bound
this wait, or share one probe run among queued pushes? Read the wait and
`warnSlotWait` before choosing.

## Look at

- `warnSlotWait` and the host-slot queue wait: LSP `workspaceSymbol`, then
  `findReferences` for its uses.
- f273 (host-slot overrun outside the total) and f157 (the probe's build
  deadline) for the shape of earlier slot and timeout changes.

## Answer looks like

A change in relais that bounds or shares the probe wait, with a test; or a
recorded no-change reason.
