+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# time out a takeover claim whose row cannot be read back on the deployed primary

## Question

Filed from the answer of [mystic-rabbit](mystic-rabbit-a-timed-out-takeover-whose-row-cannot-be-read-ba.md) (greenlift PR #1861, merged as 85ac029557). Its four drive tests use the in-memory primary; no real `programme claim` was timed out against the deployed one while its row read-back failed. Check that the kept hold lapses, that no claim file stays on the node, and that another node then starts the ticket.

## Look at

- mystic-rabbit's Resolution and `settle_lost_takeover` in `drive/fleet.rs`, with the `Pass::drop_claim_file` path in `drive/steps.rs`.
- sparse-boot's Resolution, for how a real takeover claim is timed out on the deployed primary with probe rows.

## Answer looks like

A Resolution that records one real takeover claim timed out on the deployed primary while the row read-back fails: the hold is kept and lapses at its 30 minutes, no claim file remains on the node, and a peer then starts the ticket. Use probe rows and prune them afterwards. Never pass `--steal`. If the primary cannot be reached, say so and hold.

