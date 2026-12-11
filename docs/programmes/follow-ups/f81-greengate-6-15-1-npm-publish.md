+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: greengate 6.15.2 is on npm: `@greenharness/greengate` and its six platform packages, with provenance; it carries 6.15.1's code and only the version differs.

`npm view @greenharness/greengate version` prints `6.15.2` (it was 6.15.0).
Each platform package answers `6.15.2` too: `darwin-arm64`, `darwin-x64`,
`linux-arm64-gnu`, `linux-x64-gnu`, `linux-x64-musl` and `win32-x64`. A clean
`npm install @greenharness/greengate@6.15.2` followed by
`npm audit signatures` reports 2 packages with verified registry signatures
and 2 with verified attestations, and the installed `greengate --version`
prints `greengate 6.15.2`.

- Release PR: greenharness/greengate#683 (version files and a `## v6.15.2`
  changelog section, no code).
- Release run: 48784064710 (tag `v6.15.2`), every job `success`,
  `publish to npm` included. GitHub's latest release, crates.io and the
  Homebrew tap name 6.15.2 as well.
- The tag is on the release PR's head `7018659b`, not on main's merge commit:
  greengate #684 (`slot run --detach`) merged to main while the release PR's
  checks ran, and 6.15.2 promises 6.15.1's code. That feature ships as 6.16.0
  (host-slot-admission's release ticket).
- 6.15.1 stays absent from npm. The registry took about two minutes after
  the green job to list 6.15.2.
- Plan: `docs/plans/2026-12-11-greengate-6-15-2-npm-release.md`.
