---
status: done
branch: prog/relais-modularise/direct-ibis-dotfiles-settings-template-picks-relais-or-green
repos: [relais, dotfiles]
adrs: []
ticket: relais:relais-modularise/direct-ibis-dotfiles-settings-template-picks-relais-or-green
plan-id: p-01MB08BWNE27P78RX3B6BFEEEF
---
# Settings template follows the machine

## Review panel

👉 **Decide:** none — a programme ticket; the map's approval covers it.
📍 relais, dotfiles · 2 phases · 1 merge candidate · 427 words · next: Phase 1. Panel: backend (sonnet-5-6).
**Changed by review:** the rendered greenlift settings are also compared with what `greenlift install` expects.
**Verdicts:** 1 approve; 0 carried; words 359 → 427 (×1.19).

## Picture

```
chezmoi apply renders dot_claude/settings.json.tmpl

~/.local/state/relais is        hooks, plugin, marketplace say
  a real directory         -->  relais     (today, before the cut)
  a symlink (migrated)     -->  greenlift
  absent (new machine)     -->  greenlift
```

The state directory decides which name the rendered settings carry.

## Goal

After the person switches this machine with `greenlift migrate` and
`greenlift install`, `chezmoi apply` must not write the relais hooks, plugin
and marketplace back into `~/.claude/settings.json`. Before the switch it must
write exactly what it writes today.

## Non-goals

- No `chezmoi apply` on this machine: that is the raw-fabric ticket.
- The `mcp__(relais|greenlift)__run` matcher stays: it reads both names on
  purpose, so both spellings appear on every machine.
- The other relais mentions in the dotfiles (prose, the sweep, the workflow
  that reruns jobs) belong to other tickets.

## Code review
- relais: none — markdown only
- dotfiles: none — no reviewed file type

## Behaviour

The template sets one variable, `$tool`, from the `lstat` test that
`private_dot_config/git/config.tmpl` already uses, and uses it in ten places:
seven `/usr/local/bin/<tool> hook` commands, the `<tool>@<tool>-local` plugin
key, the `<tool>-local` marketplace key, and its path
`~/.local/state/<tool>/claude-marketplace`. These are the names
`greenlift install` writes (`PLUGIN_ID`, `MARKETPLACE` in
`crates/greenlift/src/install/plugin.rs`; `marketplace` in
`crates/greenlift-core/src/paths.rs`).

`lstat`, not `stat`: `greenlift migrate` leaves a symlink at the old path, and
following it would still find a directory.

## Phases

- [x] Phase 1 — dotfiles, `dot_claude/settings.json.tmpl`, rendered to
  `.claude/settings.json`: the template chooses the name, in its own pull
  request
- [x] Phase 2 — the ticket is closed with its Resolution, after phase 1 merges:
  `docs/programmes/relais-modularise/direct-ibis-dotfiles-settings-template-picks-relais-or-green.md`

## Verification

`chezmoi execute-template` with the real configuration, on scratch homes:

- this machine's home, and a home with a real `.local/state/relais`: output
  byte-identical to the template on `origin/main`.
- a home where it is a symlink, and one without it: valid JSON; the diff
  against today is the ten lines above and nothing else; the only `relais`
  left is the matcher named in Non-goals.
- the symlink-home output, with `/usr/local/bin/greenlift` replaced by a built
  `greenlift`'s absolute path, passed through `jq -S .` (the installer only
  compares a file in its own sorted-key form) and saved as a scratch home's
  `.claude/settings.json`: that binary's `install --claude --hooks --user`
  (preview, no `--write`, run from an empty directory, `HOME` set to the scratch
  home, `CLAUDE_CONFIG_DIR` unset) prints `keep` for all seven events, then
  `nothing to do`.
- `make check` in the dotfiles passes.

## Decision log

- 2026-12-29 — done by hand, not through relais: ten substitutions in one file.

### Observed, 2026-12-29

- This machine and a real state directory: byte-identical to the old template.
- A symlinked and an absent state directory: valid JSON, ten lines differ; the
  only `relais` left is the matcher.
- greenlift 0.128.0's preview on the symlink render: `keep` on all seven
  events, then `nothing to do`, exit 0.
- `make check` in the dotfiles: passed.

## Implementation review

- dotfiles: approve-with-changes (opus, 30k, 32 s), no defect in the template;
  its two findings, results not recorded and phase 1 unticked, are fixed.
- relais: approve (opus, 91k, 42 s), no findings.

## Outcome

Phase 1 merged as fredericrous/dotfiles#87. The preview on a copy of this
machine's live settings was refused (exit 13, unsorted keys), which matters to
the machine switch; it is in the ticket's Resolution.

## Full reviews (reference)

- backend (sonnet), round 1: approve-with-changes, 37k, 47 s. #1 medium: no
  check compares the rendered hooks with the installer's; accepted.
- backend, round 2: approve-with-changes, 52k, 52 s. #1 high: that check could
  not run as written (`--claude`, sorted keys, empty directory); accepted.
- backend, on the final body: approve, 13k, 4 s.
- codex: not run, a ten-line substitution.

<!-- panel: repos=relais,dotfiles adds= reviewers=backend body-sha=ec42bc262d66 -->
