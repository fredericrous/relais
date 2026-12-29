+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# two nodes on a live primary: the losing pass leaves the row unchanged

## Question

Fix [true-donkey](true-donkey-a-losing-node-s-pass-claims-and-gives-back-a-row.md)
(greenlift PR #1602, merged as a10f062f) passes on a `FakeState`. On a live
shared primary with two nodes, does the losing node's later pass leave the
row's epoch and hold unchanged, and does the owner's node print no `lease lost`?

Both nodes need the new build. A node still on the old build makes the passing
claim, so the check is void unless both run the fix.

## Look at

- `crates/greenlift/src/shared_state/tick.rs`: `renew`, the read before the claim.
- `crates/greenlift/tests/fleet_claim.rs`: the `FakeState` tests the fix added.
- The live primary's row for the fleet's ticket, before and after several
  passes by the losing node.

## Answer looks like

Over several passes by the losing node after a `Lost`, the row's epoch and hold
are the same before and after each pass. The owner's node prints no `lease
lost` while it renews. If either fails, a ticket names the pass, the row
before and after, and the build of each node.
