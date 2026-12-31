+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "relais-fabric"]
+++
# fabric conformance run carries the epoch case after the next relais tag

## Question

Filed from the answer of [kind-camera](kind-camera-run-the-shared-state-conformance-suite-on-the-de.md)
(greenlift PR #1813, merged as f2f3281771). shrewd-spruce's epoch case
(65a2b6e88f: each grant adds exactly one to the epoch) passed against the live
`relais-primary` only from a scratch client test, because no relais tag carries
it yet and relais-fabric's `scripts/conformance.sh` takes an exact tag. Once a
relais release carries 65a2b6e88f, move relais-fabric's `RELAIS_VERSION` past
it (beyond v0.125.0) so fabric's regular conformance run includes the epoch
case, and confirm that run passes.

## Look at

- kind-camera's Resolution (how the case was run, and the deployed build
  `relais-primary:main-9d92332`, which pins relais v0.124.0).
- relais-fabric `RELAIS_VERSION` and `scripts/conformance.sh`.
- The open follow-up [ample-delta](../follow-ups/ample-delta-relais-fabric-pr-21-bump-conflicts-on-fabric-n-a.md)
  (relais-fabric PR #21, the v0.125.0 bump, conflicts on `FABRIC_N`).

## Answer looks like

relais-fabric's `RELAIS_VERSION` names a relais tag that contains 65a2b6e88f,
and `scripts/conformance.sh` at that commit exits 0 with the epoch case listed
among the cases run. If no such tag exists yet, say so and hold.
