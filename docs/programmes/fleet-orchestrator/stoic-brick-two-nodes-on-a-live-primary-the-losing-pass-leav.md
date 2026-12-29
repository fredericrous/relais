+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: on the deployed primary, with the fix on both nodes, the losing node's passes leave the row's epoch and hold as they were, and the owner's node never prints `lease lost`.

- **What ran.** The deployed `relais-primary` on the homelab, image
  `main-9d92332`, pod `relais-primary-bb86b4b5b-kk9bc`. Two nodes,
  `probe-homelab` (the owner) and `probe-mac` (the losing one), each its own
  process of one binary built from 6edaa02806, which holds the fix. Each pass
  is the drive's own `Pass::read_launches`, run as the tick, so `renew` and the
  `lease lost` line are the shipped code.
- **Control.** The same probe with `tick.rs` from before the fix (a10f062f^1) on
  both nodes, on rows of its own.

| Row, owner's hold | Losing node's passes | Fix on both nodes | Old build on both nodes |
|---|---|---|---|
| live, owner idle | 5 | unchanged, epoch 1 | unchanged, epoch 1 |
| released, record names the owner | 5 | unchanged, epoch 1 | epoch 1 to 6, one a pass |
| lapsed by its own 1800 s | 5 | unchanged, epoch 1, the old expiry kept | epoch 1 to 6, the hold gone |
| live, owner renewing every 2 s | 10 | epoch and holder unchanged; only the owner's renewals moved the expiry | not run |

| Owner's node | Fix on both nodes | Old build on both nodes |
|---|---|---|
| 60 rounds of release then renew, the losing node passing without pause | 0 `lease lost`; epoch 61, the owner's own 60 claims | 23 `lease lost`; epoch 92 |
| 10 passes on a live hold, beside the losing node's 10 | 0 `lease lost` | not run |
| 3 passes after the lapse and after the release | 0 `lease lost` | 1 pass, 0 `lease lost`, the losing node idle |

- **The losing node** says `lease lost` once per ticket, at its first pass, and
  names the owner's node. Its later passes are answered `Lost` and print nothing.
- **Limits.** Both processes ran on the Mac with its operator certificate, so the
  nodes differ by name and session, not by host or credential. The list of
  running sessions was given to the pass, not read from launch records. No
  node was switched to `external`: the installed relais is
  0.125.0 and the fix ships from v0.129.0.
- **Built how.** The relais-fabric client at 0edc574, in a scratch copy with the
  crate rename and the `ResourceId::Decision` match arms it lacks, which are
  [bold-branch](bold-branch-relais-fabric-s-client-matches-resourceid-decisi.md)'s work.
- **Left on the primary.** Seven released rows under the repository keys
  `probe:stoic-brick` and `probe:stoic-brick-old`, slug `p`, which no map uses.
- **Evidence.** The probe's source, its runner and every log, on the Mac:
  `~/.claude/greenbelay/attestations/stoic-brick/`.
