---
status: active
branch: prog/relais-modularise/super-bolt-relais-is-greenlift-in-the-tree
repos: [relais]
adrs: [ADR-0076, ADR-0073, ADR-0080]
ticket: relais:relais-modularise/super-bolt-relais-is-greenlift-in-the-tree
plan-id: p-01MAR05VEVMTM12XP0V2VP0YJ5
---
# Relais is greenlift in the tree

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 4 phases · 2 releases · next: Phase 1. Panel: architect, backend, lang:rust, lang:typescript, platform, po, tui, unix (sonnet); codex not run.
**Changed by review:** migrate's journal sits beside its lock with intent first; old spellings stay protected and guarded; the copy test cannot touch real checkouts.
**Verdicts:** round 1 6 approve-with-changes, unix rework; round 2 7 approve-with-changes, platform approve; 12 carried; words 1427 → 2338 (×1.64).
📄 Full reviews: [reviews](2026-12-26-relais-is-greenlift-in-the-tree.reviews.md)

## Picture

```
today, on this machine (this plan leaves it as it is)
  relais 0.125.0 reads ~/.local/state/relais, relais.toml, refs/relais/*

after this plan (the tree, released as v0.126.0, not installed here)
  greenlift reads ~/.local/state/greenlift, refs/greenlift/*
  greenlift reads greenlift.toml, else relais.toml (the one fallback)

the machine cut (raw-fabric, later) runs greenlift migrate:
  ~/.config/relais       ->  ~/.config/greenlift       (symlink left)
  ~/.local/state/relais  ->  ~/.local/state/greenlift  (symlink left)
  refs/relais/*          ->  refs/greenlift/*          (each checkout)
  greenlift-migrate.json records each step; --revert <step> undoes it by name
```

The picture shows the three states: what runs here today, what the tree
holds after this plan, and what `greenlift migrate` moves at the cut.

## Goal

Step 2 of the rename window charted in t34: the binary, the crate, the
environment, the paths, the plugin, the MCP ids and the markers are
`greenlift` in this repository. `greenlift migrate` moves one machine's
relais state to the greenlift names under a lock, refuses with what to fix,
and is reversed by name. Committed files keep one fallback read, so the
fleet's `relais.toml` files work until the fleet sweep. A release is cut from
the old repository name. This machine keeps running relais 0.125.0 until the
machine cut (raw-fabric), so nothing here changes what runs on it today.

## Non-goals

- The repository transfer, the release pipeline's new home, the formula and
  `relais-fabric` (urban-timber). `fredericrous/relais` URLs and
  `fredericrous/tap/relais` stay as they are.
- The machine cut: installing greenlift here, running `greenlift migrate` on
  the live state, `greenlift install`, `chezmoi apply` (raw-fabric).
- greenbelay's owner records and `denyAgents` globs (giant-apron extends
  `greenlift migrate` for them).
- homelab and fabric names: `relais-primary`, `relais-actor(-bot)`,
  `relais-batch`, `relais-fabric` (genial-violin).
- History is not rewritten: `docs/plans/`, `docs/programmes/`, `.adr/`,
  `CHANGELOG.md`, `changes/`, the dated audit and review documents,
  `docs/design/`, and test fixture data under `tests/fixtures/`.
- No read of `RELAIS_*` environment variables (t34 chose the hard rename for
  data names).
- This repository's own committed `relais.toml` and the plan `ticket:` keys
  (`relais:<slug>/<id>`, which follow the checkout's directory name) stay
  until the fleet sweep (yellow-sail): the installed relais 0.125.0 reads
  them for every run and drive on this machine today.
- `scripts/plugin-test.sh` reads both `GREENLIFT_CHECK` and `RELAIS_CHECK` until the
  fleet sweep, since the installed relais 0.125.0 sets the latter.

## Code review

- relais: backend, lang:rust, platform, unix, tui, architect

## Behaviour

**Names in the tree** (t34's table, rows this repository owns):

| Surface | After |
|---|---|
| binary, `--version` | `greenlift`, `greenlift 0.126.0` |
| crate and directory | `crates/greenlift`, package `greenlift` |
| environment | every `RELAIS_*` read is `GREENLIFT_*`; worker environments strip both prefixes, so a nested old `relais` cannot inherit a relocated authority either |
| directories | `~/.config/greenlift`, `~/.local/state/greenlift`, socket `greenlift.sock` |
| launchd label, owned mark | `greenlift.programme-watch`, `<!-- greenlift-owned -->` |
| repository files | `greenlift.toml` read first, `relais.toml` read when it is absent (the one fallback read), `.greenlift/`, `.greenlift-holdout/` (a committed `.relais-holdout/` overlay is read, and stays protected, when the new one is absent), `greenlift-notes.md`, the in-place lock files |
| git refs | `refs/greenlift/{starts,candidates}` |
| plugin, marketplace, skills, agents, commands | `greenlift@greenlift-local`, `greenlift:greenlift-worker-*`, `/greenlift-*` |
| MCP tools | `mcp__greenlift__*` |
| markers | `greenlift:begin`/`end`, `GREENLIFT-BLOCKED:`, `GREENLIFT-SPAWN`, `GREENLIFT-CONTINUE` |
| commit identity | `greenlift <greenlift@localhost>` |

**Old spellings still read** (each is a read, never a write):

- `relais.toml` when a repository has no `greenlift.toml`. When both exist,
  `greenlift.toml` wins and `doctor` names the stale one.
- Stored values written by relais: the ledger actor `relais` and the answerer
  `relais` parse as their greenlift values. New rows are written as greenlift.
  The protocol tag key is write-only in Rust and is simply renamed.
- A stored `refs/relais/...` reference in a ledger row resolves as
  `refs/greenlift/...` when the old ref is absent, with a test that applies a
  candidate recorded before the migration.
- A repository bundle saved before the cut holds `refs/relais/*`: restoring it
  fetches those into `refs/greenlift/*` as well as the new prefix
  (`crates/greenlift-programme/src/programme/repos/clone.rs`), with a test that
  restores an old-prefix bundle.
- `greenlift install` recognises what relais installed, so it replaces it
  instead of adding a second copy: `relais hook` command hooks in
  `~/.claude/settings.json`, `relais:begin`/`end` blocks in agent and
  instruction files, and the `relais@relais-local` plugin with its
  `relais-local` marketplace, which it uninstalls.

**Unmigrated machine**: when `~/.local/state/relais` or `~/.config/relais` is
a real directory, its greenlift counterpart is absent and no `GREENLIFT_*_DIR` override relocates that directory, commands that read
or write them refuse (exit 3) with `relais state not migrated: run
greenlift migrate --dry-run`, and create nothing. `migrate`, `doctor`,
`--help` and `--version` still run.

**`greenlift migrate`** moves this machine once:

```
greenlift migrate [--dry-run] [--revert [<step>...]] [--repo <path>]...
```

- Holds an exclusive lock (`~/.local/state/greenlift-migrate.lock`) for the
  whole command; a second migrate waits for none and exits 3 naming the
  holder.
- Refuses (exit 3, Blocked; nothing moved) with one line per cause, each naming its
  fix: a live run, claim, launch or held host slot in the relais state; any
  `<git-dir>/relais-inplace/*.json` marker in a checkout or its worktrees; the
  relais orchestrator not stopped (`relais orchestrator stop`); a relais
  socket that answers; a greenlift directory that already holds files and
  that no journalled step created (move it aside); an unreadable relais ledger;
  any of `RELAIS_CONFIG_DIR`, `RELAIS_STATE_DIR`, `GREENLIFT_CONFIG_DIR` or
  `GREENLIFT_STATE_DIR` set (unset it; migrate moves only the default
  directories).
- Steps, each with a name, done in this order, each recorded in
  `~/.local/state/greenlift-migrate.json` (beside the lock, outside every
  directory a step renames), intent before the step and completion after it;
  a rerun resumes a journalled partial migrate:
  `config-dir` (rename `~/.config/relais` to `~/.config/greenlift`, leave a
  symlink at the old path), `state-dir` (the same for `~/.local/state/relais`),
  `socket` (remove a stale `relais.sock`), `refs:<repo>` (one per checkout the
  ledger's runs name, plus each `--repo`: every `refs/relais/*` becomes
  `refs/greenlift/*` in one `git update-ref --stdin` transaction),
  `launchd` (boot out and remove `relais.programme-watch`, when present).
- Before the first step, every checkout is checked. Checkouts are deduplicated
  by `git rev-parse --git-common-dir`; one that no longer exists is reported and
  skipped; an unreadable one, or one whose `refs/greenlift/*` target already
  differs, is a refusal. Each has a test.
- `--dry-run` prints the steps on stdout and refusals on stderr, moves nothing, and exits 3 if it would refuse, else 0. Exit codes: 0 done, 1 a step failed, 2 usage (including an unknown step name), 3 refused or locked; `docs/cli.md` lists them. All output goes through the closed-pipe-safe writers (`cli/ctx.rs`), so `| head` never stops a migration. Nothing prompts.
- `--revert` undoes every recorded step in reverse order; `--revert
  state-dir refs:/path` undoes only those named. A reverted step leaves the
  journal. `--revert` takes the same lock and refuses on the same causes on the
  greenlift side (live run, claim, launch, slot, orchestrator, socket).
  `launchd` saves the plist beside the journal before removing it, and its revert restores and bootstraps it. `socket` is one-way (a stale socket holds nothing), and `--revert` says so.
- A second run after a full migrate prints `nothing to move` and exits 0.
- Each step prints one line with its name as it completes. A step that fails
  prints the step, the cause, the steps already done, and the commands to
  resume (`greenlift migrate`) or undo (`greenlift migrate --revert`).
- The journal is written (temp file, then rename) with a step's intent before the step and marked done after. A rerun or `--revert` checks each unfinished intent against the disk and completes or undoes it, so SIGINT, SIGTERM or a crash at any point is recoverable; a test interrupts between each operation.
- `migrate` and `doctor` name each set `RELAIS_*` variable and its
  `GREENLIFT_*` replacement (the value is never read).
- It ends by printing what it does not do: `greenlift install`, `chezmoi
  apply`, restarting Claude Code sessions, `greenlift orchestrator start`.

**Release**: `v0.126.0` is tagged on `fredericrous/relais`. Its archives are
`greenlift-0.126.0-<target>` holding a `greenlift` binary. The tap job is
skipped for this release line, since rewriting `Formula/relais.rb` to point
at a greenlift archive would break `brew upgrade` here before the machine
cut; `verify-brew`, which needs it, skips with it, and the channel table in
the run summary says the tap is not armed. urban-timber moves the formula and
turns both jobs back on (a leftover this ticket hands to the fold).

From the merge until `v0.126.0` is published, the installers on `main` ask
for a `greenlift-*` archive that no release holds, and fail. The tag follows
the merge at once; a failed release is fixed forward.

## Rollback

- Tree and release: revert the merge commit by PR (restores the installers) and
  mark `v0.125.0` as the latest release. The `v0.126.0` tag is not moved or
  reused; a fix takes the next version.
- Migrated machine: `greenlift migrate --revert` moves files and refs back. It
  does not rewrite rows or event lines greenlift wrote afterwards, which relais
  0.125.0 may not read. Revert is safe only before greenlift's first write;
  raw-fabric copies the state directory before migrating.

## Phases

- [ ] Phase 1 — mechanical rename, one commit holding the moves (`git mv
  crates/relais crates/greenlift`, the plugin's agent files) and the
  text: `Cargo.toml`, `Cargo.lock`, `crates/**`, `claude-plugin/**`,
  `install/install.sh`, `install/install.ps1`, `scripts/*.sh`,
  `scripts/*.py`, `Makefile`, `greengate.conf`, `greenspotter.toml`,
  `relais.toml` (its commands and its `[[risk]]` paths, which must match `crates/greenlift/src/{adapter,coordinator}/**`), `.github/workflows/*.yaml`,
  `README.md`, `docs/cli.md`, `docs/INTEGRATIONS.md`, `docs/SPEC.md`,
  `docs/router-protocol.md`, `docs/shared-state.md`, `docs/quiet-runs.md`,
  `features/*.md`. A script rewrites `relais`, `Relais` and `RELAIS` with
  the exclusions above, and the left-overs are fixed by hand.
- [ ] Phase 2 — the old-spelling reads: `crates/greenlift-core/src/paths.rs`
  (policy file names, plus one shared resolver that checks `greenlift.toml` then `relais.toml` in each directory of the upward walk), `crates/greenlift-verify/src/repo.rs`, the direct reads in `crates/greenlift/src/cli/{ctx,doctor,native,recipe}.rs`,
  `crates/greenlift-admission/src/workspace/mod.rs`,
  `crates/greenlift-ports/src/records.rs`,
  `crates/greenlift-programme/src/programme/repos/clone.rs`,
  `crates/greenlift-routing/src/learn/decision_label.rs`,
  `crates/greenlift/src/install/settings.rs`,
  `crates/greenlift/src/install/mod.rs`,
  `crates/greenlift/src/install/plugin.rs`, `crates/greenlift/src/doctor/*.rs`,
  `claude-plugin/hooks/consent.ts` (onboarding treats `relais.toml` as an
  existing policy and writes nothing) and the `init` command, `claude-plugin/hooks/guards.ts` (until acid-garden the guards deny both `.config/greenlift` and `.config/relais` paths to `machine.toml`, and both the `greenlift` and `relais` command names),
  with a test per read. Spawned sessions and workers drop every `RELAIS_*`
  variable beside the `GREENLIFT_*` names they drop today
  (`crates/greenlift-programme/src/programme/launch.rs`), with a test on the
  child's environment. `PROTECTED_PATH_PREFIXES`
  (`crates/greenlift-admission/src/workspace/mod.rs`) lists both
  `greenlift.toml` and `relais.toml` until acid-garden, with a test for each. Reclaim and clone (`programme/reclaim/repository/git.rs`, `programme/repos/clone.rs`) preserve both `refs/relais/*` and `refs/greenlift/*`, and both `.relais/` and `.greenlift/`, before removing a checkout, with a test.
- [ ] Phase 3 — `greenlift migrate`: `crates/greenlift/src/migrate/mod.rs`,
  `crates/greenlift/src/cli/mod.rs`, `crates/greenlift/tests/migrate.rs`,
  `docs/cli.md`, and the unmigrated-machine refusal (`doctor` creates no
  directory on an unmigrated machine).
- [ ] Phase 4 — release: `.github/workflows/release.yaml` (archive names,
  the tap job off), `changes/relais-is-greenlift.md`,
  `docs/programmes/relais-modularise/super-bolt-relais-is-greenlift-in-the-tree.md`
  (Resolution), the workspace version bump (`Cargo.toml`, `Cargo.lock`) and
  the `## v0.126.0` section of `CHANGELOG.md` (the `guard` job requires both;
  take the next free minor if 0.126.0 is taken), merged by PR, then the tag
  through the `tag-release` skill.

## Verification

| Check | Input | Expected |
|---|---|---|
| build and gates | `greengate commit` (fmt, clippy, nextest on the workspace) | all pass |
| plugin TypeScript | the plugin's own test and type check (`scripts/plugin-test.sh`) | pass |
| missed names | `git grep -n -i relais` over `crates`, `claude-plugin`, `install`, `scripts`, `.github` | only the reads and non-goals listed above, each by name |
| census | `LIST=1 docs/programmes/relais-modularise/t34-name-census.sh` for this repository | in-tree count falls from 2880; every remaining hit belongs to a named old-spelling read or non-goal, with a count per class recorded in the Resolution, and 0 unclassified |
| migrate on a copy | a copy of `~/.local/state/relais` and `~/.config/relais` under a scratch `HOME`, a scratch clone holding `refs/relais/*`; before the first migrate, every `repo_path` in the copied ledger is rewritten to a scratch clone and copied claims, launches and host slots are cleared; `git for-each-ref refs/relais refs/greenlift` is saved for every real checkout the original ledger names | dry run lists the steps; migrate moves them and leaves symlinks; `greenlift` reads the moved ledger (`greenlift report`); a second migrate says `nothing to move`; `--revert` restores the relais layout byte for byte (`diff -r`) and the scratch clones' refs; the dry run names no path outside the scratch directory; the real checkouts' saved ref lists are unchanged |
| refusals | the same copy with a live claim, then with a greenlift dir holding a file | exit 3, one line naming each fix on stderr, nothing moved |
| unmigrated machine | a scratch `HOME` with real relais directories and no greenlift ones; a state-reading command, then `doctor` | the command exits 3 naming `greenlift migrate --dry-run`; after both, no greenlift directory exists |
| fallback read | a scratch repository with only `relais.toml`, then with both | profile read from `relais.toml`; then from `greenlift.toml`, and `doctor` names the stale file |
| release | a `workflow_dispatch` rehearsal on the branch, then the `v0.126.0` workflow | every job that runs is green, `publish-tap` and `verify-brew` skipped; the downloaded `greenlift-0.126.0-aarch64-apple-darwin` archive, unpacked in a scratch directory on this machine, answers `greenlift --version` |

## Decision log

- 2026-12-26 — this repository keeps its committed `relais.toml` until the
  fleet sweep, because the installed relais 0.125.0 reads it for every run
  and drive here today; greenlift reads it through the fallback.
  decided-by: agent (ADR-0080).
- 2026-12-26 — stored values (ledger actor, answerer) accept
  the relais spelling on read, because migrated ledgers and run records hold
  it and t34 keeps old rows as history. decided-by: agent (ADR-0080).
- 2026-12-26 — the tap job is off for this release, because the formula is
  urban-timber's and a `relais` formula pointing at greenlift would move this
  machine before its cut. decided-by: agent (ADR-0080).
- 2026-12-26 — round 1 grew the body from 1427 to about 2200 words (×1.5),
  past the ×1.25 bound; with no person in a drive the agent took the
  additions, which are migrate's crash, refusal and output rules and the
  release window. decided-by: agent (ADR-0080).
- 2026-12-26 — the `relais` copy of the binary (a copy, never a symlink,
  ADR-0073) is written at install by the formula urban-timber moves and by
  raw-fabric on this machine, not built as a second cargo target, which
  would double the release build. decided-by: agent (ADR-0080).

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,lang:typescript,platform,po,tui,unix body-sha=7a01df1171a8 -->
