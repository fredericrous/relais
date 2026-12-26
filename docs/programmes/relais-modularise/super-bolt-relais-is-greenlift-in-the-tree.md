+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["pale-glen-greengate-and-greenbelay-read-both-names", "patchy-bridge-outside-tools-read-both-names"]
repos = ["relais"]
+++
# Relais is greenlift in the tree

## Question

Rename relais to greenlift in the tree: binary, crate, env, paths, plugin, MCP ids, markers. Add `greenlift migrate` (under a lock, refusing with what to fix, reversible by name) and one fallback read for committed files. Release from the old repository name.

## Look at

- Step 2 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- A released greenlift binary; `greenlift migrate` tested on a copy of a relais state directory; the plugin's TypeScript checked for missed names, which the Rust compiler does not see.

## Resolution

gist: relais is greenlift in the tree (binary, crate, `GREENLIFT_*`, `~/.config/greenlift` and `~/.local/state/greenlift`, `refs/greenlift/*`, plugin, `mcp__greenlift__*`, markers); `greenlift migrate` moves a machine once, journalled and reversible by step, and was proved on a clone of this machine's 4.2 GB relais state; `relais.toml` stays the one fallback read; released as v0.126.1 from `fredericrous/relais` with the tap job off.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/relais-modularise/super-bolt-relais-is-greenlift-in-the-tree.md

Plan: [2026-12-26-relais-is-greenlift-in-the-tree](../../plans/2026-12-26-relais-is-greenlift-in-the-tree.md).

- **The rename.** One script rewrote `relais`, `Relais` and `RELAIS` in every
  file that is not history (plans, programmes, records, changelog,
  fixtures) and moved 407 paths (`crates/relais` is `crates/greenlift`, the
  57 plugin agents, the `/greenlift` skill). Kept: `fredericrous/relais`
  URLs and the formula (urban-timber), `relais-fabric`, `relais-actor`,
  `relais-primary`, `relais-batch` (genial-violin), and this repository's
  committed `relais.toml`, which relais 0.125.0 on this machine still reads.
- **Old spellings still read.** `relais.toml` when a repository has no
  `greenlift.toml` (one resolver, `greenlift_core::paths::policy_file`, used
  by every reader; `doctor` names a shadowed one); `relais.toml` and
  `.relais/` stay protected paths; the plugin's onboarding sees `relais.toml`
  as set up; the plugin guards match both command names and both
  `machine.toml` paths; the stored actor and answerer `relais` read as
  greenlift; `greenlift install` rewrites `relais hook` entries, reads
  `relais:begin`/`end` blocks, retires the files relais wrote and uninstalls
  `relais@relais-local` with its marketplace; reclaim and clone keep and
  restore `refs/relais/*` under `refs/greenlift/*`; `scripts/plugin-test.sh`
  reads `RELAIS_CHECK`. Spawned sessions drop every `RELAIS_*` variable.
- **`greenlift migrate`** (`crates/greenlift/src/migrate/`): steps
  `config-dir`, `state-dir`, `socket`, `refs:<repo>`, `launchd`, journalled
  in `~/.local/state/greenlift-migrate.json` before and after each acts,
  under `greenlift-migrate.lock`. On a clone of this machine's relais state
  (2342 runs, ledger taken with `sqlite3 .backup`, its 715 repo paths
  pointed at a scratch checkout holding a copy of the 1295 `refs/relais/*`):
  the live clone was refused with exit 3 and three fixes (orchestrator not
  stopped, 2 runs not over, 5 claims) and nothing moved; once quiesced,
  `--dry-run` listed three steps, `migrate` moved them in 4.7 s with
  symlinks left, a second run said `nothing to move`, `greenlift report`
  read the moved ledger, and `--revert` restored a tree `diff -r` finds
  identical to its pristine twin. The 8 real checkouts the ledger names kept
  their refs unchanged.
- **Release**: `v0.126.1` (PR #1459; `v0.126.0` was tagged and never published, its release stopped by a Windows test build the migrate tests broke, fixed forward in #1458) from `fredericrous/relais`, archives
  `greenlift-<version>-<target>`, `publish-tap` off (`if: false`) and
  `verify-brew` skipped with it, so this machine stays on relais 0.125.0
  until the cut.
- **Census**, this repository's tracked files after the rebase: 3092 hits
  on `origin/main`, 281 on the branch, each in a class: test fixtures 89,
  decision records 49, `greenlift migrate` 36, install replacing what relais
  installed 27, `relais.toml`/`.relais/` fallback and protection 19,
  repository URL, formula and installer notes 18, plugin guards and
  onboarding 9, old run refs read 8, `RELAIS_*` named or dropped 8,
  `RELAIS_CHECK` 6, the holdout overlay default 5, stored values read 4,
  fabric names 2, generated AGENTS.md 1.
- **Deviations from the plan**, each decided-by: agent (ADR-0080): no
  command refuses on an unmigrated machine (a check of the person's real
  home refused this repository's own suite on the one machine holding relais
  state; `migrate` already refuses to move into a greenlift directory that
  holds files, `doctor` names what is left, and the installer tells a relais
  machine to migrate first); this repository's `relais.toml` is untouched,
  its `[[risk]]` paths included, since they feed its authority hash and an
  edit would stale this machine's trust grant at merge (they move at the
  machine cut, where the person grants anyway); the holdout overlay
  default stays `.relais-holdout/` (the fingerprint a holdout confirmation
  binds hashes it, so renaming it voids every confirmation); stored
  `refs/relais/...` strings in ledger rows have no reader (refs are named
  from run ids), so nothing maps them; worker runs strip no environment
  today and greenlift reads no `RELAIS_*`, so only spawned sessions drop
  them.

