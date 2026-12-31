+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a real takeover claim killed at the drive's 300 s wall on the deployed primary printed `taken over from` on stderr; the line is in the timeout error's tail only when the claim had printed it itself.

- **What ran.** The deployed `relais-primary`
  (`main-9d92332@sha256:348ea1dd040081ec…`, 0 restarts), from two nodes on this
  Mac, `probe-a` and `probe-b`, on 2026-12-31, set up as rural-nectar's were: a
  private build of origin/main (dbf46d2119) linked to the relais-fabric client
  at 0edc574, two scratch programmes `r1` and `r2`
  under the key `probe:sparse-boot`, stand-in ticket sessions. `probe-a`
  started each `t1` and pushed its branch; the leases lapsed by their own
  30 minutes. `probe-b`'s `programme drive` then took each over, and its
  `programme claim` child reached the wall. No `--steal`.
- **How the claim was held.** A library loaded into the node's greenlift
  processes (beside the one that fakes the host name) stops only a
  `programme claim`, for good: the primary, the grant and the drive's wall were
  real, the hang was not a slow primary.
- **Both cases.** In both, the row went from epoch 3 to 4 with its session
  cleared, the drive's own line reached stderr, and the pass released the hold
  (`programme holders`: `no holds`).

| Claim stopped | stderr | Timeout error |
|---|---|---|
| `r1`: after the grant and the clear, at the claim file's rename, before it printed | `greenlift: r1 t1 taken over from probe-a (86d9b1a6-…): its lease lapsed` | `programme claim t1: timed out after 300 s; this pass releases the claim, the next one tries again`: no tail |
| `r2`: done, its lines printed, never exiting | the same line for `r2`, from `probe-a (0512757f-…)` | `timed out after 300 s (greenlift: r2 t1 taken over from probe-a (0512757f-…): its lease lapsed \| greenlift: claimed alpha r2 t1); …` |

- **The tail is not where to read it.** It holds what the child wrote, cut to
  its last three lines, cut to their last 200 characters, so it is empty in the
  first case, and a longer output or long slugs and ids can lose part or all of
  the takeover line in the second. The drive's own
  line, read back from the row, is whole in both.
- **Afterwards.** A `--dry-run` of `probe-b` said `would start r1 t1 from its
  branch: its recorded start never ran` (and the same for `r2`), so the next
  pass would try again (dry run only).
- **Not run.** `was not taken over` and `may have been taken over from`: the
  ticket asks for one of the three lines, and the unit tests hold the other two.
- **Probe rows.** Two lease rows, two fleet rows and the beats of `probe-a` and
  `probe-b` were listed, then deleted in one transaction; the listing after is
  empty, and the other 35 lease rows and 4 fleet rows hashed the same before and
  after. `probe:lofty-bean`'s rows are pure-noodle's and were left; its two
  beats are the ones deleted here (the same node names, written again by this
  run). Evidence and the delete script:
  `~/.claude/greenbelay/attestations/sparse-boot/`, on the Mac.
