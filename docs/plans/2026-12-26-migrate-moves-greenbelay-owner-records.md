---
status: done
branch: prog/relais-modularise/giant-apron-greenbelay-owner-records-and-denyagents-globs-mo
repos: [relais, dotfiles]
adrs: [ADR-0073, ADR-0076, ADR-0080]
ticket: relais:relais-modularise/giant-apron-greenbelay-owner-records-and-denyagents-globs-mo
plan-id: p-01MARXNWCS9QHSQJFBFGVGMTX5
---
# Migrate moves greenbelay owner records

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais, dotfiles · 3 phases · 2 PRs · next: Phase 1. Panel: architect, backend, lang:rust, po, tui, unix (sonnet), codex.
**Changed by review:** every included git config file is walked; moves check their result; interrupted states have a printed way out.
**Verdicts:** round 1 6 approve-with-changes; round 2 all approve; codex approve; 4 carried; words 1136 → 1520 (×1.34, unverifiable statements fixed).
📄 Full reviews: [reviews](2026-12-26-migrate-moves-greenbelay-owner-records.reviews.md)

## Picture

```
 greenlift migrate, two steps added after the six it has

 owner-records   ~/.claude/greenbelay/owners/ticket/relais
                   ---->  .../owners/ticket/greenlift   (symlink left)

 deny-agents     greenbelay.<rule>.denyAgents = relais:relais-worker-*
                   ---->  greenlift:greenlift-worker-*  (in the same file)

 old name back after its step is done  ---->  refused, naming the fix

 chezmoi template:  ~/.local/state/relais a real directory  ->  relais glob
                    otherwise (migrated, new machine)  ->  greenlift glob
```

The picture shows what each new step moves and where, and what happens when
an old name comes back later, and which glob chezmoi writes.

## Goal

`greenlift migrate` also moves the two kinds of greenbelay state that carry
relais's name: the ticket-owner records and the `denyAgents` globs. Without
it, the cut leaves the owner of each open ticket filed under `relais`, and the
haiku workers, renamed `greenlift:greenlift-worker-haiku-*`, stop matching the
glob that raises a rule to `deny` for them, with no error.

## Non-goals

- greenbelay's code. It looks a ticket record up by the directory its key
  names and matches a glob against the agent type, so both names work in the
  installed release (6.38.0) once the data has moved. The Verification proves
  that with the real binary.
- greenbelay's worktree records (`owners/worktree/<hash>.json`). They hold the
  checkout's path and are named by its hash, not by the tool's name. They
  follow the checkout's directory (yellow-sail) and are stale after 8 hours.
- The key greenlift writes: `<checkout directory>/<slug>/<id>`. It says
  `relais/…` until yellow-sail renames the checkout, and the symlink takes it
  to the same record. acid-garden removes the symlink with the others.
- Running `greenlift migrate` on this machine (raw-fabric).
- Globs in the system git config: writing it needs root, and no machine is
  known to hold one there.

## Code review

- relais: backend, lang:rust, unix, tui
- dotfiles: none — one template condition

## Behaviour

**`owner-records:<dir>`** renames `<dir>/relais` to `<dir>/greenlift` and
leaves a symlink, as `config-dir` and `state-dir` do. `<dir>` is
`<claude>/greenbelay/owners/ticket`, where `<claude>` is `$CLAUDE_CONFIG_DIR`,
else `~/.claude`, as greenbelay resolves it. The step's name carries the
directory, as `refs:<path>` does, so a revert finds it whatever the environment
says by then. It is planned when the old path is a real directory.

greenbelay may write while a directory moves, so the shared move and unmove
functions now check their result: a move that does not end with a symlink at
the old path, or a revert that finds both directories, fails (exit 1) and keeps
its journal entry.

**`deny-agents:<file>`**, one step per git config file, rewrites each
`greenbelay.<rule>.denyAgents` value that names relais's agents.

- The files are the global ones (`$GIT_CONFIG_GLOBAL`, else `~/.gitconfig` and
  `$XDG_CONFIG_HOME/git/config` or `~/.config/git/config`) and every file they
  include, `includeIf` included whatever its condition: greenbelay evaluates
  the condition in the session's repository, where `migrate` does not run.
  Each is read alone with `git config --file <f> --no-includes -z`. Exit 1
  means no value.
- A value names relais's agents when it starts with `relais` followed by `:`,
  `-` or `*`. That `relais` becomes `greenlift`; after a leading `relais:`, an
  agent name starting the same way is rewritten too. So
  `relais:relais-worker-haiku-*` becomes `greenlift:greenlift-worker-haiku-*`,
  and `relaisx:*` or `my-relais-*` is left alone.
- Each value is replaced in one `git config --file <f> --fixed-value
  --replace-all` call, under the key as git lists it, so no crash leaves
  neither spelling. When the new value is already in that file for that key,
  the old one is only removed.
- The journal records each key, old value and whether the new one was already
  there, before anything is written. A rerun adds records and never rewrites
  one. A revert puts back exactly those values; one the person has since
  removed stays removed. Values are restored, not always their order or bytes.
- Output: the step's line, then one line per value (key, old -> new, or "old
  removed, new already there"), in `--dry-run`, `migrate` and `--revert`, which
  also names each value it left removed.

**Refusals** (exit 3, nothing moved, one line per cause with its fix):

| State | Fix named |
|---|---|
| `ticket/greenlift` exists beside a real `ticket/relais`, and the journal has no `owner-records` entry | greenbelay may have written it: copy its records into the old one, then a pasteable `mv` that sets it aside |
| `owner-records` is journalled (done, or stopped mid-move or mid-revert), and a real directory is at `ticket/relais` beside `ticket/greenlift` | copy the records still needed into the new directory, then a pasteable command that sets the old one aside and restores the symlink |
| `deny-agents` is done for a file, and a relais glob is back in it | the pasteable `git config --file … --fixed-value` command: `--replace-all`, or `--unset-all` when the new value is there |
| a git config file cannot be read | the error, and to fix the file |

`doctor` names each leftover on its own line with its own command: before the
move, that it is not migrated; after it, that an old name is back.

The closing "next" list says `chezmoi update` in place of `chezmoi apply`, so
the template change below is pulled before it renders.

**chezmoi** writes the glob: `private_dot_config/git/config.tmpl` line 137
holds `denyagents = relais:relais-worker-haiku-*`, and raw-fabric runs
`chezmoi apply` right after the migration, which would bring the old glob back.
The template renders the relais glob while `~/.local/state/relais` is a real
directory, and the greenlift one otherwise (migrated, or a new machine).

## Phases

- [x] Phase 1 — the two steps, their journal field, refusals and doctor lines:
  `crates/greenlift/src/migrate/mod.rs`,
  `crates/greenlift/src/migrate/steps.rs`,
  `crates/greenlift/src/migrate/journal.rs`,
  a new child `crates/greenlift/src/migrate/globs.rs` for the git config step,
  `crates/greenlift/src/migrate/tests.rs`,
  `crates/greenlift/src/cli/mod.rs`, `crates/greenlift/src/doctor/mod.rs`; the
  step names and what they move in `README.md`; a
  `changes/migrate-greenbelay-state.md` fragment.
  `Layout` carries the owners directory and the global git config files. The
  CLI and doctor fill them from the environment; `Layout::under(home)` alone
  stays inside `home`, so no test reaches the real ones.
  Tests, each on a scratch home:
  - owner records: after `migrate`, the record is read at
    `owners/ticket/greenlift/<p>/<t>.json` and through the old path; `--revert`
    restores the tree;
  - globs: after `migrate`, git answers the greenlift glob and no relais one,
    other values kept; `--revert` restores the values; an included file is
    edited in place, as is one behind an `includeIf` that does not hold here; a
    value already in both spellings leaves one, and its revert leaves both; a
    home with no glob, and one with no git config, has nothing to move;
  - an interrupted `deny-agents` (intent journalled, one of two values
    replaced) is finished by a rerun and undone by a revert;
  - a move and a revert that find the other directory back fail and keep their
    journal entry; the next run refuses with the table's command, and after it
    both `migrate` and `--revert` finish with every record kept;
  - each refusal in the table, with nothing moved, and its command, run as
    printed, clears it;
  - the doctor lines, before the move and after an old name comes back;
  - the rename rule on the examples above.
- [x] Phase 2 — dotfiles, one PR: `private_dot_config/git/config.tmpl` in a
  worktree of the dotfiles repository; no `chezmoi apply` here (raw-fabric).
- [x] Phase 3 — close the ticket:
  `docs/programmes/relais-modularise/giant-apron-greenbelay-owner-records-and-denyagents-globs-mo.md`,
  in the relais PR.

No release is cut: urban-timber cuts the next greenlift release, from the new
repository, before raw-fabric runs `greenlift migrate`.

## Verification

Each on a scratch copy, never the live home, with `XDG_CONFIG_HOME`,
`GIT_CONFIG_GLOBAL` and `CLAUDE_CONFIG_DIR` unset.

| Check | Expected | Actual |
|---|---|---|
| copy of this machine's `~/.local/state/relais` (quiesced, no repos), `owners/ticket` and git config under a scratch `HOME`; built `greenlift migrate --dry-run`, then `migrate` | both steps listed, then moved | both listed by `--dry-run`, then moved, exit 0; the state directory was the copy without ledger, runs, claims and live-process files, and its orchestrator stopped first |
| installed `greenbelay owner show --ticket greenlift/<p>/<t>` on that home, before and after | no owner recorded, then the owner | before: `no owner recorded`; after: the recorded owner |
| installed `greenbelay hook` on a symbol grep from agent `greenlift:greenlift-worker-haiku-default`, before and after | advised, then refused | before: advised; after: `permissionDecision: deny` |
| `migrate` again; then with a relais glob added back; then with `ticket/relais` a real directory again | nothing to move; refused with the command; refused with the fix | `nothing to move`; exit 3 with the `--unset-all` command; exit 3 with the copy-then-`mv`-and-`ln -s` fix |
| the printed command run as pasted, then `migrate` | nothing to move | exit 0, then `nothing to move` |
| `greenlift doctor` before `migrate`, after it, and with a relais glob back | not migrated; no line; an old name is back | three `not migrated` lines; none; `an old name is back` with the command |
| `--revert` | owner tree byte-identical; git config holds its original values | `diff -r` identical; git config identical |
| the migrated git config against the new template's render, for the `denyagents` lines | no difference, so `chezmoi apply` has nothing to ask there | no difference |
| `chezmoi execute-template` on the template, with a scratch home holding a real `relais` state directory, a symlink, and none | relais glob; greenlift; greenlift | relais; greenlift; greenlift |

## Decision log

- 2026-12-26 — decided-by: agent (ADR-0080): the old ticket directory stays as
  a symlink, because the checkout is still called `relais` between the cut and
  yellow-sail, and every claim made in that time is keyed `relais/…`.
- 2026-12-26 — decided-by: agent (ADR-0080): the greenbelay repository is not
  touched, though the ticket lists it: nothing in it needs to change.

## Implementation review

Round 1 on tree f93e03344917: five approve-with-changes, nothing fixed yet; the
findings are listed in the [reviews](2026-12-26-migrate-moves-greenbelay-owner-records.reviews.md). Each was answered (relais run `run-6638c056708ef-8e9d`, and the Actuals above).

A second round (implementation review, backend, lang:rust, unix, tui) found: a
vanished config file marked done; a lossy owners path or glob value; an unclear
fix for an existing `ticket/greenlift`; a revert that claims a move when nothing
moved. Each is fixed. A revert with neither directory says "nothing to move
back" and drops the entry. No test reaches the non-UTF-8 owners path: APFS
refuses such a name.

<!-- panel: repos=relais,dotfiles reviewers=architect,backend,lang:rust,po,tui,unix,codex body-sha=aa5ac63cfb5d -->
