+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a claim killed between its grant and the clear keeps the row

## Question


Filed from the answer of [shrewd-spruce](shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node.md) (greenlift PR #1766, merged as 65a2b6e88f). A takeover claim killed after the primary
granted it but before the old session is cleared from the row leaves the row
naming the old session. That keeps the ticket on the old node and blocks every
other one. The fault is older than shrewd-spruce; the drive now reports it
(`was not taken over: the row still names <node> (<session>)`) but does not
repair it.

## Look at

- shrewd-spruce's Resolution and the read-back on the claim's timeout path in
  `drive/fleet.rs`.
- How the takeover clears the old session after the grant, and what a later
  pass on either node does with a row whose grant is its own but whose session
  was not cleared.

## Answer looks like

A pass that finds such a row finishes the clear (or releases the grant) so the
ticket can move again, with a test on the in-memory primary that fails without
the change. Never pass `--steal`.
