+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the dotfiles settings template names relais while its state directory is real, and greenlift after the migration or on a new machine.

- fredericrous/dotfiles#87, merged 2026-12-29. One variable, set by the `lstat`
  test `private_dot_config/git/config.tmpl` uses, fills the seven hook
  commands, the plugin key, the marketplace key and its path.
- With the state directory present, `chezmoi execute-template` gives the same
  bytes as before. With it absent, or a symlink, ten lines change to the
  greenlift spellings. The `mcp__(relais|greenlift)__run` matcher stays, since
  it reads both names on purpose.
- greenlift 0.128.0's own install preview finds nothing to change in the
  greenlift output once its keys are sorted.
- `chezmoi apply` was not run.
- For [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md): on a copy
  of this machine's live `settings.json`, `greenlift install --claude --hooks
  --user` (preview) refuses the hooks part with exit 13, because the file's
  keys are not in greenlift's sorted form. The hooks then come from the
  `chezmoi apply` that follows, so do not chain the two with `&&`.
- Plan: [2026-12-29-settings-template-follows-the-machine](../../plans/2026-12-29-settings-template-follows-the-machine.md).
