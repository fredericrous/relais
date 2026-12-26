+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["super-bolt-relais-is-greenlift-in-the-tree"]
repos = ["relais", "homebrew-tap", "relais-fabric"]
+++
# Repository and formula move to greenlift

## Question

Transfer the repository to `greenharness/greenlift`, move the release pipeline, installers and formula, and check the `relais-fabric` build, which pins a public tag and clones by URL. Create nothing at the old name; no pointer release (ADR-0076).

## Look at

- Step 3 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- A release built from the new name, the formula installing it, and `relais-fabric` building.

## From super-bolt

- Turn `publish-tap` and `verify-brew` back on (the tap job is off until the formula moves).
- Ship the `relais` binary copy in the formula: a copy, never a symlink.
- Repin the PR CI's `programmes` step from relais 0.125.0 to a greenlift release.
