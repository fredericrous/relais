+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# time out a real takeover claim on the deployed primary

## Question


Filed from the answer of [shrewd-spruce](shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node.md) (greenlift PR #1766, merged as 65a2b6e88f). Its six tests use the in-memory primary; no real
`programme claim` was timed out against the deployed one during a takeover.

## Look at

- shrewd-spruce's Resolution and `a_claim_granted_then_lost_says_the_takeover`
  in `drive/fleet/tests.rs`.
- The takeover as run on the deployed primary in rural-nectar, and the claim's
  wall in the drive.

## Answer looks like

A Resolution that records one real takeover claim timed out on the deployed
primary: the `taken over from` (or `was not taken over` / `may have been
taken over from`) line reaches stderr, and whether it also appears in the
timeout error's tail. Use probe rows and prune them afterwards. Never pass
`--steal`. If the primary cannot be reached, say so and hold.
