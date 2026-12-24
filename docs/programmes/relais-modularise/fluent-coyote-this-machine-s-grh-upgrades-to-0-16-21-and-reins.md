+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# this machine's grh upgrades to 0.16.21 and reinstalls greengate and workflow

## Question

Upgrade this machine's grh to 0.16.21, then run `grh install greengate workflow`, so that the copies grh places, `~/.claude/skills/worktree-sweep/sweep.py` and `~/.local/bin/retro-weekly`, read greenlift's state names. This is the step [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) needs first: its commands do not cover it.

## Look at

- The Resolution of [windy-kelp](windy-kelp-skills-release-and-grh-pin-bump.md): grh 0.16.21 pins skills 0.39.0 for both the skills tarball and `retro-weekly`; this machine's copies are not upgraded yet.
- The Resolution of [solid-amulet](solid-amulet-chezmoi-applies-the-sweep-tool.md): the chezmoi-placed sweep tool already reads both names.

## Answer looks like

- `grh` on this machine reports 0.16.21.
- `grh install greengate workflow` prints `retro-weekly: upgraded to 0.39.0`.
- `~/.claude/skills/worktree-sweep/sweep.py` and `~/.local/bin/retro-weekly` both mention `greenlift`.
- The map's Handoff holds [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (the machine switch) behind this ticket.
