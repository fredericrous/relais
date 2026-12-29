+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = ["direct-ibis-dotfiles-settings-template-picks-relais-or-green", "dotted-hare-raw-fabric-runbook-continues-past-install-exit-1", "deep-prism-find-what-writes-greenlift-state-before-the-migr", "humid-kite-a-release-carries-the-migrate-set-aside-and-raw", "urban-timber-repository-and-formula-move-to-greenlift", "hasty-alder-grh-releases-the-catalog-marker", "windy-kelp-skills-release-and-grh-pin-bump", "solid-amulet-chezmoi-applies-the-sweep-tool", "nifty-inlet-raw-fabric-drops-its-stale-direct-ibis-lines"]
repos = ["chezmoi", "homebrew-tap"]
+++
# This machine switches to greenlift

## Question

Switch this machine to greenlift. A drive cannot do it, since it stops the drive, and trust grants are the person's to give. With no live run, claim or lease, from a plain shell:

```
relais orchestrator stop
brew uninstall fredericrous/tap/relais && brew install fredericrous/tap/greenlift
greenlift migrate
greenlift install --claude --hooks --user --write   # exits 13; see below, do not chain with &&
chezmoi apply
greenlift orchestrator start
greenlift doctor
```

Then restart every Claude Code session. These commands are the charted form, superseded by "Checked on this machine, 2026-12-27" below: the ticket that builds `greenlift migrate` (super-bolt) corrects them here when what it builds differs, and a `/usr/local/bin` copy of the binary needs sudo.

## Look at

- Step 4 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- `greenlift doctor` passes, `claude` sessions reach the `mcp__greenlift__*` tools, and `chezmoi apply` writes no `relais hook` entry back.

## Runbook from super-bolt

Before the commands above: copy the state and config directories (`~/.local/state/relais`, `~/.config/relais`). Run `greenlift migrate --dry-run`, then `greenlift migrate`, before any other greenlift command. Move this repository's `relais.toml` `[[risk]]` paths to `crates/greenlift/src/{adapter,coordinator}/**` together with the trust re-grant, since until then those directories get no required review.

## Runbook from urban-timber

The tap formula `greenlift` (from `packaging/homebrew/greenlift.rb`) is published by the release and conflicts with `relais`, so `brew uninstall relais` comes before `brew install`, and `relais orchestrator stop` before both. It installs `greenlift` and a copy named `relais`. The tap writes no `formula_renames.json` entry and keeps `Formula/relais.rb`, so no machine switches early. After `greenlift migrate`, in `fredericrous/homebrew-tap`: add `"relais": "greenlift"` to `formula_renames.json`, remove `Formula/relais.rb`, and check that `brew update && brew upgrade` takes an installed relais to greenlift on seeded state. Until then `brew install fredericrous/tap/greenlift` on another machine with relais installed refuses, naming the conflict.

## Checked on this machine, 2026-12-27

This section replaces the command block and both runbooks above where they differ.
Nothing was switched.

**Not ready yet.** Two things make the charted commands fail:

1. The dotfiles template still writes relais. `dot_claude/settings.json.tmpl` on
   dotfiles `origin/main` writes seven `/usr/local/bin/relais hook` entries,
   `relais@relais-local` and the `relais-local` marketplace path, so
   `chezmoi apply` writes them back after `greenlift install`. Its
   `private_dot_config/git/config.tmpl` already follows the machine (`lstat` of
   `~/.local/state/relais`); the settings template needs the same switch.
2. The live chezmoi checkout is behind and on a side branch
   ([weary-stork](../follow-ups/weary-stork-bring-live-chezmoi-checkout-to-main.md),
   open). A full apply from it would also delete live configuration
   ([nutmeg-vessel](../follow-ups/nutmeg-vessel-reconcile-dotfiles-source-with-live-machine-conf.md),
   open). Do not run `chezmoi apply` until both and point 1 are closed.

`~/.local/state/greenlift` already exists: `drive/` locks and a
`ledger.sqlite` written 2026-12-26 22:40 by a worktree build of greenlift
([deep-prism](deep-prism-find-what-writes-greenlift-state-before-the-migr.md)).
From greenlift v0.129.0 on, `greenlift migrate` sets such a directory aside
itself, renaming it to the first free
`~/.local/state/greenlift.before-migrate[-n]` and printing a `set aside` line
(`would set aside` on `--dry-run`), when it holds only empty, unheld drive locks
and a ledger with no row beyond its schema. A lock a run still holds, an
unreadable directory or ledger, or anything else in it still refuses (exit 3),
with nothing moved. Do not move it by hand unless `migrate` refuses and its
message says to.

Then, from a plain shell with every Claude Code session closed:

```bash
relais orchestrator stop
relais slots          # repeat until ticket sessions and event runs both read 0
brew update           # the local tap predates Formula/greenlift.rb
cp -a ~/.local/state/relais ~/relais-state.bak && cp -a ~/.config/relais ~/relais-config.bak
brew uninstall fredericrous/tap/relais && brew install fredericrous/tap/greenlift
greenlift --version   # must be 0.129.0 or later
greenlift migrate --dry-run; echo "exit $?"   # must print exit 0 (3: refused)
```

Go on only when `greenlift --version` reads 0.129.0 or later (else `brew update
&& brew upgrade greenlift` and check again) and the dry run printed `exit 0`
and, when the stray directory is still there, a `would set aside` line. On a
refusal, do what its message says and run the dry run again.

```bash
greenlift migrate; echo "exit $?"   # must print exit 0
```

Paste the rest only once it printed `exit 0`. On exit 3 (refused) nothing
moved: do what its message says and run it again. On exit 1 a step failed and
earlier steps may already be done: fix the cause it prints, then run
`greenlift migrate` again, which resumes.

```bash
greenlift install --claude --hooks --user; echo "exit $?"           # preview: exit 13 expected
greenlift install --claude --hooks --user --write; echo "exit $?"   # exit 13 expected; without flags it installs nothing for the user
chezmoi diff          # read it, then:
chezmoi apply
grep -c 'relais hook' ~/.claude/settings.json       # must print 0
greenlift orchestrator start
greenlift doctor
```

Both `greenlift install` lines end with exit 13 (`NotFullyApplied`), and the
block goes on past them. The live `settings.json` is not in greenlift's sorted
JSON form, so greenlift refuses to edit its hooks, and its message says to
replace `/usr/local/bin/relais hook` by hand: do not, since `chezmoi apply`
writes the greenlift hook entries from the template
[direct-ibis](direct-ibis-dotfiles-settings-template-picks-relais-or-green.md)
landed. `--write` still applies the rest: the three agents, the plugin
marketplace, and `claude plugin install`, which adds
`greenlift@greenlift-local` and the `greenlift-local` marketplace to
`settings.json` (checked on a copy of the live file with `HOME` pointed at a
scratch directory, 2026-12-29, greenlift 0.128.0). Any exit other than 0 or 13
stops the switch. Read `chezmoi diff` before `chezmoi apply`.

No sudo is needed: `/usr/local/bin/relais` is a Homebrew symlink. The state
directory is 1.8 GB, with 54 GB free. grh 0.16.21 and its sweep and retro
copies are already in place.

After the switch, in this order:

- `greenlift trust show`, and `greenlift trust grant` if it asks. Then move the
  `[[risk]]` paths in `relais.toml` from `crates/relais/src/{adapter,coordinator}/**`,
  which no longer exist, to `crates/greenlift/src/{adapter,coordinator}/**`.
  Until then those directories get no required review.
- In `fredericrous/homebrew-tap`: add `"relais": "greenlift"` to
  `formula_renames.json`, remove `Formula/relais.rb`, and check that
  `brew update && brew upgrade` takes a seeded relais install to greenlift.

## Handoff

held: the switch runs from a plain shell with every Claude Code session closed and no live claim, and the trust grant is the person's to give (no sudo). It needs greenlift v0.129.0 or later, whose `greenlift migrate` sets the stray greenlift state aside itself ([humid-kite](humid-kite-a-release-carries-the-migrate-set-aside-and-raw.md)). It waits first on [direct-ibis](direct-ibis-dotfiles-settings-template-picks-relais-or-green.md) (the dotfiles settings template) and follow-ups [weary-stork](../follow-ups/weary-stork-bring-live-chezmoi-checkout-to-main.md) and [nutmeg-vessel](../follow-ups/nutmeg-vessel-reconcile-dotfiles-source-with-live-machine-conf.md). The commands are in "Checked on this machine, 2026-12-27" above.
