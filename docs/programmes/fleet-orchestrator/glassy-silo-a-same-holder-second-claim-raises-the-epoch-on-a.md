+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: Confirmed on a real primary: a second claim by the same holder raises the epoch (1 to 2), and a write sent under the earlier epoch is refused as `LeaseLost`; no follow-up holds the `external` gate for this.

Run on 2026-12-28, on this host: the `relais-primary` binary built from
relais-fabric `228b0bc`, on a throwaway PostgreSQL 17.12 cluster. The caller was
the real relais-fabric client, linked for the run to greenlift `f681aabd50`, so
the hand-over and the withdrawal are the code of `tick.rs`. A local relay added
the operator's certificate header, as the front proxy does. The programme was
`scratch/probe`, with no live ticket. `crates/primary/src` and
`crates/primary/schema` are the same at `228b0bc` as at `a295d6a`, the commit the
homelab's deployed image is tagged with. The deployed primary itself was not called.

Two claims by one holder, with no release between (epochs read from the `lease` table):

| Step | Holder | Epoch | Answer |
|---|---|---|---|
| claim 1 | `operator:s1` | 1 | granted |
| claim 2 | `operator:s1` | 2 | granted |
| row write under epoch 1 | `operator:s1` | 2 | `LeaseLost` |
| row write under epoch 2 | `operator:s1` | 2 | written |
| claim by another holder | `operator:s2` | 2 | `Held` by `s1` |

`tick::hand_over` from a driver to `s1`, then `tick::withdraw`, then the late write:

| Step | Epoch | Result |
|---|---|---|
| hand-over | 2 | `Written`, the row names `s1` |
| withdrawal | 3 | `Nothing` left; released, no session on the row |
| late row write under epoch 2 | 3 | `LeaseLost`; the row still names no session |

The late write was sent after the withdrawal had returned, which is the order
the fence is for; no call was delayed in flight.

In the source, `Request::Acquire` in relais-fabric's `crates/primary/src/lib.rs`
adds one to the epoch for a hold that is free, lapsed, released or the caller's
own. Its test `crates/primary/tests/leases.rs` ("the holder asking again takes a
new epoch") already guards that, so this run adds no test.
