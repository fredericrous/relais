+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# raw-fabric runbook continues past install exit 13

## Question

Filed by the fold of
[direct-ibis](direct-ibis-dotfiles-settings-template-picks-relais-or-green.md)
from its leftovers. On a copy of this machine's live `~/.claude/settings.json`,
the preview `greenlift install --claude --hooks --user` refuses the hooks part
with exit 13, because the file's keys are not sorted. From the code, `--write`
should refuse the same way (not run). Confirm `--write`'s behaviour on a copy of
the live file (never on the live file), then correct the command block in
"Checked on this machine, 2026-12-27" of
[raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) so it expects that
exit and goes on to `chezmoi diff` and `chezmoi apply`, which write the greenlift
entries through the template direct-ibis landed. The older command block above
it chains `greenlift install && chezmoi apply`, which stops at exit 13: mark it
superseded or correct it the same way.

## Look at

- direct-ibis's Resolution, and fredericrous/dotfiles#87.
- The `install` exit codes in `crates/greenlift` (exit 13, unsorted keys).

## Answer looks like

- raw-fabric's runbook names the exit 13 and continues past it; no command
  block in it chains the install with `&&` into `chezmoi apply`.
