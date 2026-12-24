+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["grh"]
+++
# grh releases the catalog marker

## Question

Release grh with the next version, so that its `catalog.toml` carries the `greenlift:begin` marker that `foreign_markers` now reads (grh #100). Tag it with the `tag-release` skill, then check the published artifact.

## Look at

- The Resolution of [patchy-bridge](patchy-bridge-outside-tools-read-both-names.md): grh ships `catalog.toml` with its next release, not as a tag of its own.
- Its plan: `docs/plans/2026-12-23-outside-tools-read-both-names.md`.

## Answer looks like

- grh is released at a new version that contains #100; the tag is pushed after HEAD advanced.
- The published release carries `greenlift:begin` in its `catalog.toml`.
- [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (the machine switch) waits for this ticket through its `blocked_by`.
