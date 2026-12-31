+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# run the shared-state conformance suite on the deployed primary

## Question


Filed from the answer of [shrewd-spruce](shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node.md) (greenlift PR #1766, merged as 65a2b6e88f). The read-back that decides a timed-out claim was
granted relies on each grant adding exactly one to the epoch. The conformance
suite now checks that, but it has only been run on the in-memory primary.

## Look at

- shrewd-spruce's Resolution and the epoch case it added to the shared-state
  conformance suite.
- `scripts/conformance.sh` and how svelte-flock ran the suite against the
  deployed primary.

## Answer looks like

The conformance suite, the new epoch case included, passes against the deployed
`relais-primary`; a failing case is named with its output. If the primary
cannot be reached, say so and hold; do not substitute fake state.
