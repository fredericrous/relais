+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["f119-relais-tag-after-v0108"]
repos = ["homelab"]
+++
# The homelab `relais-primary` client pins the tag and drops its greenlift-core dev-dependency

## Question

After f119's tag exists, can the closed homelab client `relais-primary` (in `relais-fabric`) pin that tag, drop its dev-dependency on greenlift-core, and list `conformance` under `[dev-dependencies]` only? f78 made `conformance` imply `testing`, so the dev-dependency is redundant once the tag carries the fix. Note that `testing` also builds greenlift-core's failpoints and PTY helpers, so `conformance` must stay a dev-dependency.

## Look at

- f78's Resolution: the contract change, and the note that a client enables `conformance` from `[dev-dependencies]` only.
- The `relais-primary` client's manifest and its current `rev` pin.

## Answer looks like

A merged homelab change that pins the tag from f119, removes the greenlift-core dev-dependency, and keeps `conformance` under `[dev-dependencies]`, with the client's suite green.

## Resolution

gist: `relais-primary-client` (relais-fabric) pins relais v0.111.0 and no longer dev-depends on greenlift-core; `conformance` stays under `[dev-dependencies]` only.

relais-fabric#8 (merged at `5d64dec`) replaced the `rev` pins of `relais`,
`greenlift-core` and `greenlift-policy` with `tag = "v0.111.0"` (f119: the tag
carries f78's `6fb6a95ef`) and removed the `greenlift-core` entry with
`features = ["testing"]` under `[dev-dependencies]`. The client's suite passed
locally and in CI (`CI / conformance`), and `cargo tree -e features` still shows
greenlift-core `testing`, now through `conformance`. The ticket named the repo
`homelab`; the client lives in `relais-fabric`. Its `RELAIS_VERSION` file
(v0.107.0, the private-build tag) is not part of this change.
