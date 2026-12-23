+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = ["t33-crate-programme"]
repos = ["relais", "decisions"]
+++
# Chart the window in which relais becomes greenlift

## Question

t04 decided that the tool rename ships in one window. epic-vocabulary's t01
closed on 2026-12-16 with no vocabulary rename, so the window holds the tool
rename alone. What does it move, in what order, and what points at each name
from outside this repository? This ticket renames nothing.

## Look at

- t04 (`t04-names.md`), Resolution: the surfaces named so far (the binary,
  the plugin, the `relais.toml` key in 37 repositories, the `mcp__relais__*`
  ids, homelab).
- decisions ADR-0076 (`harness.bundle-names`) and `harness.renames`: what a
  name a program reads must follow, and the census scope.
- The two earlier censuses and what they missed: decisions
  `docs/programmes/greenrack-rename/t10-census.md` and
  `greensummit-rename/t07-census.md`, then follow-ups f43, f59, f117, f194,
  f297, f300, f358 and f359.
- Consumers outside the tree, which nothing in it names: chezmoi,
  `~/.claude` (settings, skills, agents, memory), each repository's
  `relais.toml` and plan front matter, ticket `repos` entries, the state
  directory, environment variables, the Homebrew formula, homelab.

## Answer looks like

- One row per surface: the old name, the new, who reads it, whether both
  spellings work for a time and for how long.
- A census command that lists every name a program reads, inside and
  outside the repository, with its count today; the same command, at zero
  outside an allowlist, closes the window.
- The order of the cut and what can break at each step.
- The tickets the window needs, written into this map.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/relais-modularise/t34-chart-tool-rename-window.md

gist: one window in seven tickets: the sibling tools read both names first, then relais ships as greenlift with a one-time machine migration, then the machine cut, the fleet sweep, homelab and the fabric, and a census at 0.

Charted 2026-12-23 at `fe779c8ad`. Nothing was renamed.

**The inspect run was waived** (decided-by: agent, ADR-0080):
`run-66347326f5c01-e72d` changed nothing and ended `blocked` waiting for a host
slot. Its list of in-tree names is unreviewed and nothing here rests on it:
`LIST=1` on the census prints every in-tree hit with its `file:line`.

### The choice: how old names are read

`harness.renames` (ADR-0073) allows two ways. Taken: **hard-rename the data
names**. greenlift reads and writes only the new names, `greenlift migrate`
moves this machine once (under a lock, refusing with what to fix, reversible by
name), one fallback read stays for committed files until the fleet sweep ends,
and a `relais` copy of the new binary stays until every session running at the
cut has restarted. Why not read-both for every name: 54 `RELAIS_*` spellings in
the tree, a ledger, a plugin and a marketplace would each need two readers, and
one person runs the tool. The cost: relais is public with installers and a
formula, so an outside user who upgrades has to run `greenlift migrate`. No
outside user is known; none was searched for.

The order matters because **relais accepts no second spelling today**: no
`GREENLIFT_*` read, no fallback for any name. Outside tools must learn the new
names before relais writes them.

### Surfaces

"Both" is how long the old spelling still works.

| Surface | Old → new | Who reads it | Both |
|---|---|---|---|
| Binary, `--version` text | `relais` → `greenlift` | people, hooks, merge driver, `release.yaml`, `greenspotter.toml` | copy until sessions restart |
| `relais hook` matcher (`install/settings.rs:912` matches the file name) | → `greenlift hook` | `install`, `doctor`, `~/.claude/settings.json` | migration must match the old name to rewrite it |
| Crate `relais` (the others are already `greenlift-*`) | → `greenlift` | Cargo, Makefile, CI | no |
| Env `RELAIS_*` | → `GREENLIFT_*` | relais, plugin hooks, installers; greengate (`RELAIS_SESSION_ID`), grh and the sweep (`RELAIS_STATE_DIR`), homelab launchers | no |
| `~/.config/relais`, `~/.local/state/relais` (ledger, runs, claims, launches, marketplace, socket) | → `…/greenlift` | relais, plugin guards, grh, worktree sweep | moved once, symlink left |
| Launchd `relais.programme-watch`, `relais-owned` mark | → `greenlift.…` | `install`, launchctl | migration removes the old one (none installed on 2026-12-23) |
| `relais.toml` | → `greenlift.toml` | relais, greengate, greenbelay; 43 repositories | until the sweep ends |
| `.relais/`, `.relais-holdout/`, `relais-notes.md`, inplace lock files | → `.greenlift…` | relais, worker sessions | no: cut when no run is live |
| `refs/relais/{starts,candidates}` | → `refs/greenlift/…` | relais, ledger rows that name a ref | moved by the migration (3515 refs here) |
| Git config: merge driver `/usr/local/bin/relais …`, `denyagents = relais:…` | → new path and ids | git, the agent-blocking filter | no |
| MCP `mcp__relais__*` (9 tools) | → `mcp__greenlift__*` | Claude Code, greenbelay rules, settings matcher, skills | old kept in greenbelay until sessions restart |
| Plugin `relais@relais-local`, skills, `/relais-*` commands, agents `relais:relais-worker-*` (57 files) | → `greenlift…` | Claude Code, greenbelay, `~/.claude` | no |
| Markers `relais:begin`/`end`, `RELAIS-BLOCKED:` | → `greenlift…` | `install`, grh `skills.rs`, the router | installer and grh read both until the sweep ends |
| Ledger actor value `relais` | new rows `greenlift` | reports | old rows stay, read as history |
| Ticket keys `relais:<slug>/<id>`, `repos = ["relais"]`, plan `ticket:` | → `greenlift…` | `programme` commands, push guards | until the sweep ends (they follow the checkout's directory name) |
| Slot-lease marker writer version (greengate `marker.rs`) | → names greenlift | every heavy job on the host | greengate reads both |
| Repository `fredericrous/relais`, release archives, installers | → `greenharness/greenlift` | install scripts, `bump-tap.py`, `relais-fabric` | GitHub redirects; create nothing at the old name |
| Formula `fredericrous/tap/relais` | → `greenlift` | brew | no pointer release (ADR-0076) |
| Commit identity `relais <relais@localhost>`, CI `ci@relais` | → `greenlift` | git, signature check | old commits stay |
| `relais-primary`, `relais-actor(-bot)`, `relais-batch`, repo `relais-fabric` | → `greenlift-…` | homelab manifests, database, Forgejo, the fabric client | decided by that ticket |

`LIST=1` on the census gives the in-tree list with `file:line` per name; the
rows above were checked by hand where they cite a file.
`RELAIS_MAIN_RED_GUARD` is read at `programme/main_ci.rs:11`.

### Census

[`t34-name-census.sh`](t34-name-census.sh), allowlist
[`t34-name-census.allow`](t34-name-census.allow) (empty today). It reads each
checkout's `origin` default branch as last fetched, not worktrees; a worktree
takes the rename on rebase.

```
docs/programmes/relais-modularise/t34-name-census.sh          # counts
LIST=1 docs/programmes/relais-modularise/t34-name-census.sh   # and the hits
```

Before-count: 7910 (2026-12-23). Of it: `refs/relais/*` 3515, relais's own
tracked lines 2880, homelab 315, greenbelay 213, open tickets with `repos`
naming relais 173, files named after it 110, `~/.claude` memory files 101,
relais-fabric 100, greencrag 74, active plans 51, git config 50, greengate 44,
skills 39, grh 30, chezmoi 24. Three repositories had no `origin` ref and
were skipped: frontninja2, greenanchor, jellyfish. The ledger schema holds no
`relais`; its stored values are not counted. Not read: `machine.toml` (the
person's, holds grants).

The window closes when `total` is 0.

### What the earlier censuses missed, and where it lands here

Stale generated skill gates, a lint message and a persisted widget id (f117);
a repository id kept in state (f194); active plans still using the old name
(f297 of the greengate rename) and old ticket ids (f300); programme commands
resolving `repos` by directory name (f59, f358, f359). Each is a row above or a
step below; the census counts plans, tickets and git config for that reason.

### Order of the cut, and what breaks

1. **Outside readers accept both** (greengate, greenbelay, grh, skills,
   chezmoi tools, homelab launchers), released and installed. Skipped:
   greenbelay's relais rules stop firing with no error when the ids change.
2. **relais becomes greenlift in the tree**, with `greenlift migrate` and the
   fallback read. Released from the old repository name. Risk: a name missed in
   the plugin's TypeScript, which the Rust compiler does not check.
3. **Repository transfer, release pipeline, formula.** `relais-fabric` pins a
   public tag and clones it by URL: check its build after the transfer.
4. **Machine cut**, with `relais orchestrator stop`, no live run, claim or
   lease: install, migrate, `greenlift install`, `chezmoi apply` in the same
   step (an older chezmoi source writes the `relais hook` entries back),
   restart sessions, start. A drive cannot run this: it stops the drive. Trust
   grants may not survive the file rename; a grant is the person's to give.
5. **Fleet sweep**: `relais.toml`, open tickets and plans, the checkout's
   directory, worktrees, memory files.
6. **homelab and the fabric**: database, namespace and bot account renames
   need downtime and their own rollback.
7. **Census at 0**, then remove the fallback reads and the `relais` copy.

The window starts after t35 and t37 close: both move files that step 2
rewrites.

### Tickets the window needs

| # | Ticket | Type, mode | Repositories | After |
|---|---|---|---|---|
| A: [pale-glen](pale-glen-greengate-and-greenbelay-read-both-names.md) | greengate and greenbelay read both names | task, afk | greengate, greenbelay | t35, t37 |
| B: [patchy-bridge](patchy-bridge-outside-tools-read-both-names.md) | grh, the skills and chezmoi tools and homelab launchers read both names | task, afk | grh, skills, chezmoi, homelab | t35, t37 |
| C: [super-bolt](super-bolt-relais-is-greenlift-in-the-tree.md) | relais is greenlift in the tree, with `greenlift migrate` | task, afk | relais | A, B |
| D: [urban-timber](urban-timber-repository-and-formula-move-to-greenlift.md) | The repository and formula move to greenlift | task, afk | relais, homebrew-tap, relais-fabric | C |
| E: [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) | This machine switches to greenlift | task, hitl | chezmoi | D |
| F: [yellow-sail](yellow-sail-fleet-committed-names-follow-greenlift.md) | The fleet's committed names follow | task, afk | every repository with a `relais.toml` | E |
| G: [genial-violin](genial-violin-homelab-and-fabric-names-follow-greenlift.md) | homelab's and the fabric's relais names follow | task, afk | homelab, relais-fabric | E |
| H: [acid-garden](acid-garden-census-at-zero-and-old-reads-removed.md) | The census reads 0 and the old reads go | task, afk | relais, greengate, greenbelay, grh | F, G |

## Handoff

2026-12-23, stopped for a Mac restart. The closure and the eight tickets are
pushed on `prog/relais-modularise/fold-t34-close` at `f032fcdf`; this note is a
later local commit. Next: push this branch, open its PR, merge on green. No
relaunch of the ticket is needed. The census script was not re-run to the end.
