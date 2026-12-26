+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = ["urban-timber-repository-and-formula-move-to-greenlift", "hasty-alder-grh-releases-the-catalog-marker", "windy-kelp-skills-release-and-grh-pin-bump", "solid-amulet-chezmoi-applies-the-sweep-tool"]
repos = ["chezmoi", "homebrew-tap"]
+++
# This machine switches to greenlift

## Question

Switch this machine to greenlift. A drive cannot do it, since it stops the drive, and trust grants are the person's to give. With no live run, claim or lease, from a plain shell:

```
relais orchestrator stop
brew uninstall fredericrous/tap/relais && brew install fredericrous/tap/greenlift
greenlift migrate
greenlift install && chezmoi apply
greenlift orchestrator start
greenlift doctor
```

Then restart every Claude Code session. These commands are the charted form: the ticket that builds `greenlift migrate` (super-bolt) corrects them here when what it builds differs, and a `/usr/local/bin` copy of the binary needs sudo.

## Look at

- Step 4 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- `greenlift doctor` passes, `claude` sessions reach the `mcp__greenlift__*` tools, and `chezmoi apply` writes no `relais hook` entry back.

## Runbook from super-bolt

Before the commands above: copy the state and config directories (`~/.local/state/relais`, `~/.config/relais`). Run `greenlift migrate --dry-run`, then `greenlift migrate`, before any other greenlift command. Move this repository's `relais.toml` `[[risk]]` paths to `crates/greenlift/src/{adapter,coordinator}/**` together with the trust re-grant, since until then those directories get no required review.

## Runbook from urban-timber

The tap formula `greenlift` (from `packaging/homebrew/greenlift.rb`) is published by the release and conflicts with `relais`, so `brew uninstall relais` comes before `brew install`, and `relais orchestrator stop` before both. It installs `greenlift` and a copy named `relais`. The tap writes no `formula_renames.json` entry and keeps `Formula/relais.rb`, so no machine switches early. After `greenlift migrate`, in `fredericrous/homebrew-tap`: add `"relais": "greenlift"` to `formula_renames.json`, remove `Formula/relais.rb`, and check that `brew update && brew upgrade` takes an installed relais to greenlift on seeded state. Until then `brew install fredericrous/tap/greenlift` on another machine with relais installed refuses, naming the conflict.
