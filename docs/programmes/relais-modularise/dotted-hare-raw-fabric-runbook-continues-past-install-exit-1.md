+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `--write` also exits 13 and refuses only the hooks; raw-fabric's runbook now expects exit 13 and goes on to `chezmoi diff` and `chezmoi apply`.

- Checked on a copy of the live `~/.claude/settings.json`, with `HOME` pointed
  at a scratch directory and greenlift 0.128.0 built from `origin/main`; the
  live file kept its checksum. The preview and `--write` both exit 13
  (`NotFullyApplied`, `crates/greenlift/src/cli/outcome.rs`): the file does not
  round-trip through greenlift's canonical JSON writer, so `plan_hooks`
  (`crates/greenlift/src/install/settings.rs`) returns `Unrenderable`.
- The ticket expected `--write` to refuse without running. It does run: it
  writes the three agents and the plugin marketplace and runs
  `claude plugin marketplace add` and `claude plugin install`, which add
  `greenlift@greenlift-local` and the `greenlift-local` marketplace to
  `settings.json`. Only the hooks are refused, and the refusal message says to
  replace `/usr/local/bin/relais hook` by hand, which the runbook now says to
  leave to `chezmoi apply`.
- [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md): both
  `greenlift install` lines in "Checked on this machine, 2026-12-27" echo their
  exit and expect 13, and a paragraph after the block explains what is
  applied and what the template writes. The charted block above it is marked
  superseded, and its `greenlift install && chezmoi apply` is split onto two
  lines.
