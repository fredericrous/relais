+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the epoch case passes against the deployed relais-primary itself (epochs 1, 2, 3, 4 after a real 1801 s lapse, then 5 after a release), and the whole suite passes on the build it runs.

- **What is deployed.** The one `relais-primary` pod runs
  `relais-fabric/relais-primary:main-9d92332@sha256:348ea1dd040081ec…`,
  Running with 0 restarts (read with `kubectl` on 2026-12-31). Fabric 9d92332
  pins relais v0.124.0.
- **The epoch case on the live primary.** No relais tag carries shrewd-spruce's
  case yet (65a2b6e88f came after v0.129.0), and fabric's
  `scripts/conformance.sh` only takes an exact tag. So the case, as it reads on
  origin/main, was copied into a scratch client test in a detached worktree of
  fabric 9d92332 (on the v0.124.0 API, which has the same calls). It was run
  through `external_factory()` on this Mac's `primary.env`
  (`https://relais-primary.daddyshome.fr/v1`, node `mac`, its client
  certificate), which the primary accepts as an operator. A real clock cannot be
  moved, so the lapse was waited out in real time: 1801 s. Output:
  `granted t1 … at epoch 1`, then after the wait epochs 2, 3 and 4 (a taker's
  grant and two re-claims, each one above the last), the row reads epoch 4,
  `resume` answers 4 for all three, epoch 5 and the pre-tenure epoch are
  `lease_lost`, and after a release the next grant is epoch 5. `test result: ok.
  1 passed … finished in 1803.64s`.
- **The whole suite on the deployed build.** `scripts/conformance.sh` at fabric
  9d92332 (the image's commit), on a local Postgres 17, exits 0. Every primary,
  wire and client test passes, `the_whole_suite_passes` included: v0.124.0's
  suite with the clock, the fleet rows among them. This is how svelte-flock ran
  it. It is a fresh primary per check on a scratch database, not the deployed
  instance: the clock-moving checks need a clock only a test primary has.
- The same scratch epoch test passes on a harness primary of 9d92332 as well
  (epochs 1 to 5, 2.09 s).
- **Left on the live primary.** The run's leases are under repo key
  `conf-kind-camera-conformance-68014-0`: the first holder's lease lapsed and the
  last grant was released, so nothing is held. The ticket rows stay, with no
  record on them, and no node reads that key.
- No failing case. Nothing changed in relais or relais-fabric; the scratch
  worktrees were removed.
