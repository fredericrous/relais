+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: this machine runs grh 0.16.21, and its `sweep.py` and `retro-weekly` are the skills 0.39.0 copies, which read both `relais` and `greenlift`; three locally edited skill files were left as they are.

decided-by: agent (ADR-0080): `sweep.py` was handed back to grh by restoring the
version its receipt records, instead of `grh install workflow --replace`, which
would also overwrite local edits in other files.

Done 2026-12-25:

- `brew upgrade fredericrous/tap/grh` took grh from 0.16.19 to 0.16.21.
- `grh install -y greengate workflow` exited 0 and printed
  `retro-weekly: upgraded to 0.39.0`. It also updated the `create-verify-skill`,
  `plan-review` and `retro` skills, and left `~/.claude/settings.json` unchanged.
- That run skipped `~/.claude/skills/worktree-sweep/sweep.py` ("exists and grh did
  not place it"): the copy differed from the one in grh's receipt. It was
  byte-identical to skills commit `a435032`, so it held no local edits. The
  receipt's version (skills `4e535e1`) was put back, and a second
  `grh install -y workflow` upgraded the file.
- Both files are now byte-identical to skills v0.39.0, and each mentions
  `greenlift`. The sweep's `relais_run_of` finds a run under
  `~/.local/state/relais` and under `~/.local/state/greenlift`, and none under
  another directory. A dry run (`--repo relais`) works. The Monday
  `retro-weekly` launchd job is loaded.
- grh still skips three files, which match no committed skills version and so
  hold local edits: `~/.claude/skills/worktree-task/SKILL.md`,
  `~/.claude/skills/tag-release/SKILL.md` and `~/.claude/agents/browser-check.md`.
  They were not touched. `--replace` would back them up and overwrite them.
