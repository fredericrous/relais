+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Do the registered-tool tool.call catch answers hold in a live session?

## Question

f28 measured, in `claude plugin test` (Claude Code in the checkout), that a
thrown `tool.call` hook on `mcp__relais__onboard`, `trust`, `trust_holdouts`,
`decide` and `feedback` answers its caller with its `.catch`. CI pins Claude
Code 2.1.291; that version was not checked live. Does a live session on 2.1.291,
with the relais plugin installed, give the same answer?

## Look at

- `claude-plugin/tests/catch-answers.test.ts`: the five tests and the probe
  shape they use.
- f28's Resolution and f25's probe (a throwing hook with a `.catch` returning
  a marker, asserted through `$.tool.call`).
- A live session of the plugin: trigger one hook throw per tool in a scratch
  repository and read what the caller received.

## Answer looks like

For each of the five tools, the live caller gets the `.catch` answer. Where
one does not, the hook catches its own failure inside its body, as f25 did,
and the test change is filed with it. A live result that differs from the
plugin test is a finding in this map, not a silent edit.
