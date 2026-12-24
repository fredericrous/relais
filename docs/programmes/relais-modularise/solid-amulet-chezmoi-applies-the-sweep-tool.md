+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["chezmoi"]
+++
# chezmoi applies the sweep tool

## Question

Run `chezmoi apply` on this machine, so that the sweep template (chezmoi #84's matcher and sweep, which read `greenlift` else `relais`) is installed before the machine switch. `relais hook` entries stay until the machine switch runs `greenlift install` again.

## Look at

- The Resolution of [patchy-bridge](patchy-bridge-outside-tools-read-both-names.md): chezmoi applies on `chezmoi apply`; an apply before E installs the sweep tool, and E runs it again for the `relais hook` entries.
- The commands of [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md), which apply chezmoi again after `greenlift install`.

## Answer looks like

- `chezmoi apply` exits 0, and the sweep tool it writes reads both spellings.
- [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (the machine switch) waits for this ticket through its `blocked_by`.

## Resolution

gist: the sweep tool and the run-fork matcher from dotfiles #84 are installed on this machine and read both `relais` and `greenlift`; it was a targeted apply, because a full `chezmoi apply` would delete live configuration, so the drift must be reconciled before the machine switch.

Done 2026-12-24, from dotfiles `origin/main` at `faafadc` (a temporary detached
worktree used as `--source`):

- `chezmoi apply` of `~/.claude/tools/worktree-sweep/sweep.py` alone exited 0,
  and `chezmoi verify` of it exits 0. The file held no local edits before.
- The installed tool's `relais_run_of` returns the run for a path under
  `~/.local/state/relais` and under `~/.local/state/greenlift`, and none for
  another directory. A dry run (`--repo dotfiles`) works.
- The matcher in `~/.claude/settings.json` is now
  `mcp__(relais|greenlift)__run`. This was a one-line edit, not a chezmoi
  apply of the file, for the reason below.

A full `chezmoi apply` was not run (decided-by: agent (ADR-0080)). Its preview
showed that it would:

- in `~/.claude/settings.json`, remove a `greenbelay hook` entry, the
  `herdr-agent-state.sh` session hook and `promptCacheTtl`, and add
  `advisorModel`;
- in `~/.config/git/config`, remove the `greenbelay "agent-preferred-model"`
  stance and the `greengate "ship"` section, and change the gate-runner image
  pin;
- in `~/.claude/CLAUDE.md`, remove the note on cancelled `macos-latest` jobs;
- remove the old retro-weekly script, and run the package, fisher and
  retro-unload scripts.

The live chezmoi checkout, `~/.local/share/chezmoi`, is also not on main: it is
on `chore/claude-model-sonnet`, with one unpushed commit (`44bda22`) and without
#84. A plain `chezmoi apply` from it writes the old sweep and matcher back. The
machine switch ([raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md))
runs a plain `chezmoi apply`, so both must be settled before it.
