+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greengate"]
+++
# greengate's npm packages reach the next patch release

## Question

The v6.15.1 release run (greengate, 2026-12-11) published the GitHub release,
crates.io and the Homebrew tap, but its `publish to npm` job failed: a first
attempt had hit a Sigstore transparency-log 500, and the later runs found
`@greenharness/greengate-linux-arm64-gnu@6.15.1` NOT on npm while Sigstore
already logged that exact tarball (409). The workflow says no re-run can
publish it with provenance: release the next patch. Cut the next greengate
patch with its next change (or alone) so `@greenharness/greengate` and its
platform packages exist on npm at a version whose tarballs are new entries.

## Look at

- greengate run 48761681304 (tag v6.15.1), job `publish to npm`.
- The `tag-release` skill, and `npm view @greenharness/greengate versions`.

## Answer looks like

`npm view @greenharness/greengate version` names a version newer than 6.15.0
and every platform package of it is on npm. The Resolution names the version.
