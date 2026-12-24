+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["skills", "grh"]
+++
# skills release and grh pin bump

## Question

Release the skills repository, so that its worktree sweep and `retro-weekly` read both state directories (greenharness/skills #168), then bump the skills pin wherever grh holds it, so that a `grh` update places the new sweep and retro.

## Look at

- The Resolution of [patchy-bridge](patchy-bridge-outside-tools-read-both-names.md): the skills sweep and retro are read from the repository, so a `grh` update places them.
- Its plan: `docs/plans/2026-12-23-outside-tools-read-both-names.md`.

## Answer looks like

- skills is released with #168 in it; the tag is pushed after HEAD advanced.
- grh's pin names that release, and the bump lands through merge-when-green.
- [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (the machine switch) waits for this ticket through its `blocked_by`.

## Resolution

gist: skills 0.39.0 is released with #168, and grh 0.16.21 pins it for both the skills and `retro-weekly`; this machine's copies are not upgraded yet.

decided-by: agent (ADR-0080): skills takes a minor version; grh gets its own
patch release, since the catalog is compiled into the binary and a merged pin
alone would reach nobody.

Plan: `docs/plans/2026-12-24-skills-release-and-grh-pin.md`.

- skills [v0.39.0](https://github.com/greenharness/skills/releases/tag/v0.39.0)
  is on `136bd45`, the head of its main, which contains #168.
- grh held two pins on skills: the skills tarball (0.38.4) and the
  `retro-weekly` tool (0.37.0). Both moved to 0.39.0 in grh
  [#102](https://github.com/greenharness/grh/pull/102). Tag
  [v0.16.21](https://github.com/greenharness/grh/releases/tag/v0.16.21) is on
  its merge commit `c9eb687`; every job of the Release workflow passed.
- The released binary, run in scratch homes: a fresh `grh install workflow` and
  an upgrade from 0.16.20 each placed a `sweep.py` and a `retro-weekly`
  byte-identical to the 0.39.0 release. The crate and the tap formula carry the
  same version and sums.
- On this machine, the copies grh placed, `~/.claude/skills/worktree-sweep/sweep.py`
  and `~/.local/bin/retro-weekly`, do not read greenlift's names yet. The sweep
  tool chezmoi places already does
  ([solid-amulet](solid-amulet-chezmoi-applies-the-sweep-tool.md)).
- Leftover to file: before
  [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md), whose commands
  do not cover it, upgrade this machine's grh to 0.16.21, then run
  `grh install greengate workflow`. Its receipt records the installed
  `retro-weekly` as placed by grh and unchanged, so grh will upgrade it.
