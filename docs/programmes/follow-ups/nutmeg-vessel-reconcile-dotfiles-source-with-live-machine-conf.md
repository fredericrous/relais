+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["chezmoi"]
+++
# reconcile dotfiles source with live machine config

## Question

Reconcile the dotfiles source with this machine's live `~/.claude/settings.json`, `~/.config/git/config` and `~/.claude/CLAUDE.md`, so that a plain `chezmoi apply` from `main` removes nothing still in use. The preview of a full apply (from [solid-amulet](../relais-modularise/solid-amulet-chezmoi-applies-the-sweep-tool.md)'s Resolution) would remove a `greenbelay hook` entry, the `herdr-agent-state.sh` session hook, `promptCacheTtl`, the `greengate "ship"` git section, the `agent-preferred-model` stance and the `macos-latest` cancellation note; change the gate-runner image pin; and run the package, fisher and retro-unload scripts. For each item, keep the live value or the source value, record which, then check the preview removes nothing live.

## Look at

- The Resolution of [solid-amulet](../relais-modularise/solid-amulet-chezmoi-applies-the-sweep-tool.md): the full preview's list of changes.
- The commands of [raw-fabric](../relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md), which run a plain `chezmoi apply`.

## Answer looks like

- `chezmoi diff` from `origin/main` removes no live setting, git section or hook entry.
- `chezmoi verify` exits 0 after a targeted apply.
- Runs before [raw-fabric](../relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md), the machine switch, which runs a plain `chezmoi apply`. Recorded here because `blocked_by` names only tickets on the same map.
