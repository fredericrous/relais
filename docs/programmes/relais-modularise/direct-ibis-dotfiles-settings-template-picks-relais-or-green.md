+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["chezmoi"]
+++
# dotfiles settings template picks relais or greenlift

## Question

On dotfiles `origin/main`, `dot_claude/settings.json.tmpl` still writes seven
`/usr/local/bin/relais hook` entries, the `relais@relais-local` plugin key and
the `relais-local` marketplace key and path. After `greenlift install`, a
`chezmoi apply` would write them back. Make the template choose `relais` or
`greenlift` by the same `lstat` test (of `~/.local/state/relais`) that
`private_dot_config/git/config.tmpl` already uses. This covers the seven hook
commands, the plugin key, the marketplace key and its path. Land it through a
dotfiles PR merged on green. Do not run `chezmoi apply` on this machine: that is
[raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md), after
weary-stork and nutmeg-vessel.

## Look at

- Point 1 of "Checked on this machine, 2026-12-27" in
  [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md).
- The `relais hook` row of the surfaces table in [t34](t34-chart-tool-rename-window.md).

## Answer looks like

- `chezmoi execute-template` of the settings template, with the relais state
  directory present, gives today's output. With it absent, it gives no `relais`
  hook, plugin or marketplace entry, and gives the greenlift spellings instead.
