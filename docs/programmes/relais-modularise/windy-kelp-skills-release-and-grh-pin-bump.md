+++
type = "task"
mode = "afk"
status = "open"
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
