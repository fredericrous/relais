+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: grh 0.16.20 is released with the `greenlift:begin` marker on GitHub, crates.io and the Homebrew tap; this machine's grh is not upgraded yet.

decided-by: agent (ADR-0080): a patch version, released without waiting for
the skills pin of [windy-kelp](windy-kelp-skills-release-and-grh-pin-bump.md).

Plan: `docs/plans/2026-12-24-grh-release-carries-the-marker.md`.

- The bump merged as grh [#101](https://github.com/greenharness/grh/pull/101).
  Tag [v0.16.20](https://github.com/greenharness/grh/releases/tag/v0.16.20) is
  on its merge commit `972967b`, which contains #100. The status
  `greensummit/main-tests` was `success` on that commit before the tag. Main's
  `ci` run there ended `failure` after it, only because `e2e (macos-latest)`
  was never acquired by a runner. Every job of the Release workflow passed.
- Published copies checked: the crate's `catalog.toml` lists both markers, the
  tap formula is at 0.16.20 with the release's checksums, and the macOS x86_64
  tarball matches its sum.
- The released binary, run in a scratch home: `grh install --replace` and
  `grh uninstall` each named the mark and left a file holding
  `greenlift:begin` unchanged. An edited file without the mark was backed up,
  then overwritten.
