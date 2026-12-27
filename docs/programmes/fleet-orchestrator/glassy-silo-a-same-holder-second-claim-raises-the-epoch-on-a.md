+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a same-holder second claim raises the epoch on a real primary

## Question

The late hand-over's withdrawal (fine-armor, PR #1543 in greenharness/greenlift)
relies on a second claim by the same holder raising the epoch, so that a write
already sent goes stale. That was only read in the relais-fabric source. Run it
against a real primary and confirm the epoch rises. This must hold before any
node goes `shared_state = "external"`.

## Look at

- `crates/greenlift/src/shared_state/tick.rs`: `withdraw` and `Abandon`.
- The relais-fabric source that implements the claim's epoch.
- A real primary on this host, in a scratch fleet with no live ticket.

## Answer looks like

A recorded run: two claims by one holder against the real primary, with the
epoch before and after the second. If it rises, the ticket closes with that
result. If it does not, the ticket names the failure and a follow-up holds the
`external` gate.
