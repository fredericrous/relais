+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A relais tag after v0.108.0 carries the `conformance` build fix

## Question

f78 (#853, merged at `6fb6a95ef`) made `conformance = ["greenlift-core/testing"]`, so a client depending on `relais` with only that feature builds. v0.108.0 predates that fix. The closed homelab client keeps a dev-dependency on greenlift-core until it can pin a tag after v0.108.0. Should a relais release be cut so the client can drop that dev-dependency?

## Look at

- f78's Resolution (the tag paragraph) and `crates/relais/Cargo.toml` `[features]`.
- `tag-release` skill: commit, check HEAD advanced, then tag, then push the tag.

## Answer looks like

A tag after v0.108.0 whose commit contains `6fb6a95ef` (f78's merge), with its release artifacts verified. Then f110 can pin it.

## Resolution

gist: no new tag needed; v0.109.0 (and v0.110.0, v0.111.0) already contain f78's `6fb6a95ef`, so f110 can pin v0.109.0 or later.

`git merge-base --is-ancestor 6fb6a95ef v0.109.0` holds; v0.109.0's
`crates/relais/Cargo.toml` carries `conformance = ["greenlift-core/testing"]`.
The release workflow concluded `success` for v0.109.0, v0.110.0 and v0.111.0,
and v0.109.0's GitHub release has 7 assets (the six platform archives and
`SHA256SUMS`). The ticket was filed before those tags were cut.
