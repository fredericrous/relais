---
status: done
branch: prog/fleet-orchestrator/t71-repositories-cloned-on-demand
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t71-repositories-cloned-on-demand
plan-id: p-01MAFY5BCYSFKZP03ZSR8PVH4A
---
# Repositories cloned on demand

## Review panel
👉 **Decide:** none — approve if a checkout may leave once origin provably holds its work.
📍 relais · 5 phases · 1 release · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Changed by review:** a lock per repository and recovery after a kill; relais's own refs kept in a bundle; proposed maps watched too.
**Verdicts:** 1 approve, 3 approve-with-changes, codex approve-with-changes; 11 carried into implementation; words 1580 → 2146 (×1.36, fixes only); remove 1, merge 0.
📄 Full reviews: [reviews](2026-12-22-repositories-cloned-on-demand.reviews.md)

## Picture

```
 disk under the floor
        |
        v
 reclaim: worktree targets, tool caches, tmp   (today, unchanged)
        |  still short
        v
 idle checkout --> remove its build output     (new source 1)
        |  still short
        v
 idle checkout --[every gate clear]--> removed, kept in repos.json
        |                                        |
        `--[a gate holds or cannot answer]       |  ticket needs it, or
                 --> kept, with the reason       |  its origin moved
                                                 v
 ticket session <---- drive <---- cloned back at the same path
```

A checkout used to stay for good; after this plan it leaves when idle and
provably safe, and comes back before the ticket session that needs it.

## Goal
Low disk stopped the drive about 15 times in 3 days. Under the floor,
relais frees the build output of idle checkouts, then whole idle checkouts
whose work is all on origin. A removed repository stays on relais's list, its
programmes stay driven, and it is cloned back before a ticket needs it.

## Non-goals
- No proactive removal: with free space above the floor nothing is removed.
- No mirror of an absent repository; its maps are read by cloning it back.
- No copy-out of `.env` files. Such a file keeps its repository (decision 3).
- No removal of a repository whose origin cannot be asked right now.
- Reflog-only commits (an amended or reset commit) are not work to keep.
- Repositories that hold no programme are not watched for a first one, as
  today (`may_hold_programmes`).

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour

**The list.** `<state>/orchestrator/repos.json` (0600, versioned, written
atomically under a lock) has one entry per main checkout under the root that
has an origin: name, origin URL, whether it is present or removed, and for a
removed one: when, origin's default-branch sha, the programmes it holds,
whatever their status, the next date one of its tickets comes due, its size, and its local
`greengate.*` / `amont.*` git config. Every tick refreshes the present ones.
A list that does not parse, or that a newer relais wrote, is never
overwritten, and then nothing is removed.

`relais programme repos` prints it (`--json` too): name, present or removed,
origin, programmes, last clone failure. Text output is one short line per
repository (name, state) with the rest indented under it. `relais programme
repos clone <name>` brings one back by hand; exit 0 cloned or already there, 1
failed (a path taken by something else is named), 2 unknown name (the message
points to `relais programme repos`).

**Two new `reclaim` sources** (named in `reclaim --help`, with how to bring a
checkout back), after the three that exist, least recently
used checkout first, stopping at the target like the others:

1. `repo-output`: `node_modules` beside or under a lockfile, `target/` beside
   a `Cargo.toml`, `.venv` beside a lockfile, `.next`, `.turbo`. The directory
   must be ignored by git, hold no tracked file and be no symlink.
2. `repository`: the whole checkout.

Listing only names and orders candidates. The gates of one candidate run just
before its step, in a dry run too, so the target or the 300 s budget stops them
without discarding work. A gate that holds is a new outcome, `Kept`, which is
not trouble; a probe that cannot answer stays `Unknown`.

*Idle*, for both: no HEAD move, no clone, and no Claude transcript for the
path within 24 h. For both, these also keep the checkout: a symlink among its
siblings that points at it (`duro-design-system` → `greenrack`), a symlink on
`PATH`'s directories or in the global `node_modules` that resolves inside it,
a process with a cwd or an open file inside (one `lsof` table, not
`lsof +D`, which did not finish on happier), a live claim or running launch
of one of its programmes, or of any programme whose ticket names it.

*Gates of `repository` alone*, cheapest first. Each keeps it when it fails,
and a probe that cannot answer keeps it too:

| gate | how |
|---|---|
| origin | an `origin` remote exists |
| worktrees | `git worktree list` shows only the checkout, prunable ones count |
| `.no-sweep` | absent |
| driven | no approved or standing map has a ready, in-flight or held ticket, a live event run, or a pause that waits on a ticket; no present map's pause names it, and no in-flight or held ticket of any map names it in `repos` |
| clean | `git status --porcelain --untracked-files=all` is empty, no merge or rebase under way, no initialised submodule, no `assume-unchanged` or `skip-worktree` entry (`git ls-files -v`), whose edits status hides |
| ignored files | every ignored path has a rebuildable component (the `lossless.rs` list plus caches: `.turbo`, `.react-router`, `coverage`, `.pytest_cache`, `.ruff_cache`, `.mypy_cache`, `.DS_Store`), or is a `.relais/tasks` contract, which `<state>/runs` also holds. Anything else keeps it, `.env` first |
| inbox | `.git/greenharness/inbox*` is absent or empty |
| config and hooks | local config holds only what a clone writes, plus `greengate.*` / `amont.*` (saved in the list, put back at the clone). A hook is a `.sample`, the greengate shim, or equal to the template's |
| work is on origin | after one `git fetch`, every commit of HEAD and of every ref is reachable from a sha that `git ls-remote origin` advertises now. Shas absent locally are left out before `git rev-list` reads them |
| open work | no local branch other than the default is still on origin and unmerged: that is an open pull request's branch, on any forge |

*What proves work is safe.* `ls-remote` advertises `refs/pull/<n>/head` on
GitHub and Forgejo, and those outlive a squash merge and a deleted branch.
Measured 2026-12-22 on 21 repositories: `--not --remotes` reports 570 commits
in greengate; this test names the 3 refs there that origin really lacks, and
none in blue-factory, schema-studio, greentopo, grid, activity-vision and
customer-vision. Left out of the refs: `refs/remotes` and the notes of the gate
tools (`refs/notes/amont-*`, `greengate-*`, `greensummit*`: cached verdicts).
The refs of relais's own runs (`refs/relais/*`: starts and candidates, on about 30
repositories) are saved with their objects in a git bundle beside the list,
verified before the removal, and put back by the clone; a bundle that cannot be
written or verified keeps the repository. A stash is a ref, so it keeps the
repository.

*The removal.* The checkout is renamed to `.relais-removing-<name>` beside
itself, which no process can enter by the old path. The gates whose answer can
change run again there: a fresh `lsof` table, `git status`, ignored files, refs,
worktrees, and claims and launches, looked up by the original name and key. A
failure renames it back. Then the list records it as removed, and only then is it deleted. The
ledger gets its intent and done lines as for every step. The tick prints one
stderr line per removed repository, with its size and the clone command.
`--dry-run` runs every gate and says `would free` or `kept: <reason>`.

*One lock per repository name* under `<state>/orchestrator` covers a removal from
before its first gate to the end of the deletion, and every clone. A pass and `launch` hold
it from the presence check until the claim is written.

*After a kill.* Every tick and every `drive --all`, whatever the free space, takes
that lock for a leftover `.relais-removing-<name>` and finishes the deletion when
the list says removed, else renames it back. A clone first deletes a leftover
`.relais-cloning-<name>`. `load::repositories` and the origin-name lookup skip
both prefixes, so neither is ever a checkout. Hand `reclaim` defers SIGINT and
SIGTERM to the end of its step, as the tick does.

**Coming back.** `drive --all`, before it reads the maps, clones each removed
repository that:
- holds any programme, a proposed one too, and whose origin default branch moved
  since the removal (`git ls-remote origin HEAD`, at most every 5 minutes, in parallel);
- has a ticket that has come due;
- a present map's pause names.

A map read this way is the same map at the same path, so claims, launches
and event records keep their keys. `driving()`, which `doctor` reads, counts a
removed repository with driven programmes. Before a pass claims a ticket it clones
each absent repository the ticket `repos` names; `launch` does the same for a
hand launch, before the claim moves. Names resolve over the present checkouts and
the removed entries together, with today's rule: the directory name first, else
the only origin of that name, and none when two claim it.

**The clone.** `git clone` runs into `.relais-cloning-<name>` and is renamed on
success. It uses the machine's own git and never prompts (null stdin,
`GIT_TERMINAL_PROMPT=0`, `credential.interactive=never`, the same for
`ls-remote`, which has a 30 s wall): ssh in batch mode, `http.<url>.sslCert` from the global config for
git.daddyshome.fr over HTTPS, and `init.templateDir` for the hooks. No
credential is stored by relais. The saved config is put back before the
rename. Wall limit 5 minutes. stderr says `cloning <name>` before and
`cloned <name> in <n>s` after. It does not start when free space less the
recorded size (1 GiB when unknown) is under the floor; the refusal gives the
three figures and the command that makes room,
`RELAIS_DISK_FLOOR_GIB=<floor + size> relais programme reclaim` (plain `reclaim`
stops 1 GiB above the floor). A clone the drive needs runs `reclaim` to that
target itself first. One clone runs at a time on the machine (`clone.lock`), and
free space is read under that lock; a busy one skips, without counting a failure.

**A failed clone** holds only what needs it: the pass prints
`skipped <id>: clone of <name> failed: <why>; retry: relais programme repos clone <name>`
on stderr, claims nothing for that ticket and starts the others. A failed attempt
makes `drive` exit 1; waiting for the next try does not. The next try waits 10 minutes, doubling to 6 hours;
`repos clone` ignores the wait. Failures, `ls-remote` ones too, are kept in the
list, and one that lasts an hour appends one `repo_clone_failed` event, which the
notifier pages. A repository not in the list behaves as today.

**Absent is not gone.** `list` and `next` print one stderr line per removed
repository that holds programmes, naming the clone command. `check` accepts a
ticket's `repos` name that is on the list as removed. `bump` of a ticket in a
removed repository says to clone it first.

## Phases
- [x] Phase 1 — the list and the clone: `crates/greenlift-programme/src/programme/repos.rs`, `crates/greenlift-programme/src/programme/repos/clone.rs`, `crates/greenlift-programme/src/programme/repos/tests.rs`, `crates/greenlift-programme/src/programme/mod.rs`
- [x] Phase 2 — the drive, `launch`, `list`, `next`, `bump` and `check` use it, and the `repos` command: `crates/relais/src/cli/programme/repos.rs`, `crates/relais/src/cli/programme/drive/tick.rs`, `crates/relais/src/cli/programme/drive/start.rs`, `crates/relais/src/cli/programme/launch.rs`, `crates/greenlift-programme/src/programme/notify.rs`, `crates/relais/src/cli/programme/list.rs`, `crates/relais/src/cli/programme/next.rs`, `crates/relais/src/cli/programme/bump.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/greenlift-programme/src/programme/load.rs`, `crates/relais/tests/programme_repos.rs`
- [x] Phase 3 — the two sources and their gates: `crates/greenlift-programme/src/programme/reclaim.rs`, `crates/greenlift-programme/src/programme/reclaim/repository.rs`, `crates/greenlift-programme/src/programme/reclaim/repository/tests.rs`, `crates/greenlift-programme/src/programme/reclaim/tests.rs`, `crates/relais/src/cli/programme/reclaim.rs`
- [x] Phase 4 — docs and release note: `docs/SPEC.md`, `changes/repositories-cloned-on-demand.md`, `docs/programmes/fleet-orchestrator/t71-repositories-cloned-on-demand.md`
- [x] Phase 5 — release, install, then the first real removal on this machine with `RELAIS_DISK_FLOOR_GIB` raised for that one command, and its clone back: `CHANGELOG.md`

## Decision log
- 2026-12-22 — build output goes before whole repositories, because it is
  where the space is (greenbelay 2.5 of 2.6 GiB, greengate 1.4 of 1.4) and
  putting it back costs one install. decided-by: agent (ADR-0080)
- 2026-12-22 — an absent repository is cloned when its origin moves, rather
  than read through a bare mirror, because every reader, claim key and session
  cwd then stays as it is. decided-by: agent (ADR-0080)
- 2026-12-22 — idle is 24 h, so one repository is removed and cloned at most
  once a day. decided-by: agent (ADR-0080)

- 2026-12-23 — `.relais/` is copied beside the bundle (at most 16 MiB) and the
  clone restores it, because `<state>/runs` does not always hold its contracts:
  old runs are pruned, and one schema-studio contract was in none of 684
  manifests. decided-by: agent (ADR-0080)
- 2026-12-23 — links from `PATH` directories, their `lib/node_modules`,
  `~/.config`, `~/.config/git`, `~/.claude` and the launch agents also keep a
  checkout: the machine's own tools are linked that way. decided-by: agent
  (ADR-0080)
- 2026-12-23 — `.git/info/attributes` and any note beside the inbox keep it, and
  the `merge.programme-map` config is accepted, since a claim writes it again.
  decided-by: agent (ADR-0080)
- 2026-12-23 — a drive exits 1 for a clone it tried, not for one that waits for
  its next try. decided-by: agent (ADR-0080)
- 2026-12-23 — the two checkout sources have their own 300 s: in a dry run on
  this machine `greenbelay board` took the whole budget of the older sources,
  so a checkout was never reached. decided-by: agent (ADR-0080)

- 2026-12-23 — by hand, `reclaim` removes a whole checkout only with `--yes`
  (`cli.args.confirm-danger`): two reviewers asked for it, and the tick, which
  is what the person asked for, still needs none. decided-by: agent (ADR-0080)
- 2026-12-23 — git-lfs objects, and another clone that borrows its objects, keep a
  checkout. A printed clone command always names `--root`, since the default
  root depends on the current directory. decided-by: agent (ADR-0080)
- 2026-12-23 — a clone refused for lack of room waits like a failed one: each try
  reclaims first, which is too much to do every minute. decided-by: agent (ADR-0080)
- 2026-12-23, after the reviews: the confirming Delta found no rework, and two
  defects (a failed config read taken for "not set"; a catch-all over our own
  enums). Of overrule, fix and hold, they are fixed, and the new tree gets a
  fresh round 1. decided-by: agent (ADR-0080).
- 2026-12-23, kept as they are: a `du` that fails records no size, so a clone
  back assumes 1 GiB (a clone out of room fails and is tried again); run refs
  that diverged in a hand clone stay as the person has them, and a line says so.
- 2026-12-23, the second round 1 (no rework): fixed, among others, a repository
  committed inside another one, whose own work no gate saw. Kept as they are:
  a drive run by hand frees room for a clone as the tick does, and its help
  says so (it is the same pass); a checkout deleted by hand is cloned with
  nothing to restore; a root whose path is not UTF-8 is refused by the list.
  decided-by: agent (ADR-0080).
- 2026-12-23: a third prefix, `.relais-leftover-<time>-<name>`, holds the rest
  of a deletion that failed when its repository is cloned back. It is only ever
  deleted, never put back.
- 2026-12-23, the last Delta left four findings, none of them a rework or a
  loss of work. They go to the follow-ups instead of a third round 1.
  decided-by: agent (ADR-0080).
- 2026-12-23: the four kept findings of that Delta and `CLAUDE_CONFIG_DIR` were fixed after all, before the first push (decided-by: agent, ADR-0080): the last one weakens a gate that guards a deletion.
- 2026-12-23: main split `load.rs` and `reclaim.rs` into modules, which moved code only. The branch was rebuilt on it as three commits, with its `load.rs` lines now in `load/origins.rs` and `load/fetch.rs`; no added line was lost (decided-by: agent, ADR-0080).

## Features

- `features/work-programme-tickets.md`: new Scenario
  `### cli:relais programme repos`, and two Rules: an idle checkout goes only
  when origin holds its work, and a removed repository is cloned back before a
  ticket that names it is claimed.

## Verification
- Tests on real git repositories in temp directories, one per gate, each
  keeping the checkout; a probe that fails keeps it; a squash-merged, deleted
  branch still advertised as `refs/pull/1/head` does not.
- A removed repository's ready ticket: `drive --all` against a stub launcher
  clones it and starts the ticket. A clone from a dead origin skips its own
  ticket and starts the other.
- A leftover of a killed clone or removal is not driven; the next clone succeeds,
  and the checkout is renamed back above the floor too. A claim taken between the
  gates and the rename keeps the repository. An edited `skip-worktree` file and an
  advertised sha that was never fetched are each covered.
- An unpublished relais candidate is readable after a removal and a clone. A
  proposed map approved on origin after its removal is driven. A removed renamed
  checkout answers to its origin's name.
- After release: `disk_low` episodes over 3 days, against 15 before.
- On this machine: `relais programme reclaim --dry-run` with a raised floor
  names what it would remove and why it keeps the rest.
- On this machine: one real removal, the bytes freed, the list entry, then the
  clone back and a later ticket of that repository running.

### Observed before the push (2026-12-23)

| check | expected | actual |
|---|---|---|
| gates, on real repositories (`reclaim::`) | each gate keeps the checkout | 47 tests pass |
| the list and the clone (`repos::`) | bundle, config and killed runs repaired | 28 tests pass |
| `programme_repos.rs`, through the binary | ready ticket started after its clone; a dead origin holds only its ticket | 13 pass |
| `programme_drive`, `_launch`, `_bump`, `_reclaim` | no change for a present repository | 42, 27, 5 and 3 pass on the rebased tree (`_relaunch` 11) |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean | clean |
| the binary on a scratch root: `alpha` idle, with `greengate.mode`, `refs/relais/run1` and `.relais/tasks/1.json` that origin lacks, and a `.env`; `reclaim --yes` | stays | `repository …/alpha kept (.env is ignored and only here)` |
| the same without `.env`: `reclaim` | stays, and names `--yes` | `kept (idle and all on origin; goes only with --yes)`; the last line says `run it again with --yes to remove 1 idle checkout(s)` |
| `reclaim --yes` | goes, recorded | the directory is gone; `repos.json` holds origin, head, config, bundle and task copy; `reclaimed.jsonl` has its `intent` and `done` lines |
| `repos clone alpha` | as it was | exit 0; the same HEAD, `refs/relais/run1` at the same sha, `greengate.mode` `rnd`, `tasks/1.json`, a clean status |
| `reclaim --dry-run` here, floor 400 GiB | names what it would remove and why it keeps the rest | 13 `repo-output` and 2 `repository` (`CLIProxyAPI`, `Cli-Proxy-API-Management-Center`) would be freed; each of the 75 other checkouts is kept with its reason; 8 min at a load average near 110 |

Two faults were found this way and fixed: the older sources spent the whole
budget, and a claim stamped more than a minute after the pass began was read as
a skewed clock's, so it did not keep its repository. The time is now read at each use.

## Implementation review

- Two cycles (round 1, Delta, confirming Delta) by `implementation-review` (opus) and backend, lang:rust, unix, tui (sonnet): no rework; last verdicts unix approve, the others approve-with-changes. A Delta after the rebase: unix and tui approve, the others approve-with-changes.
- Fixed: commits, worktrees, claims and inbox lines that came during a removal; repositories and stray files inside a checkout; saved copies lost on a git timeout, a half-made hand clone or a stale read; Ctrl-C in every phase.
- Fixed after the rebase: the idle gate reads `CLAUDE_CONFIG_DIR`; an undeletable `.relais-removing-` is set aside; two "waits" lines say what to do. Last Delta: backend, unix, tui approve, the others approve-with-changes. Kept: error wording in `recover_one` and two rarer "waits" lines; `programme bumps` says `map-not-eligible` for a removed repository.
- After the first CI run: the checkout tests are gated to unix, since three did not compile for Windows (`make lint-windows` clean).
- Last pass: 101k, 34k, 38k, 30k and 26k tokens, 19 to 89 s. After the rebase: 92k, 44k, 39k, 27k and 25k. First pass: 244k, 89k, 83k, 88k and 73k.

## Outcome
<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=901cd5f66226 -->
Shipped in v0.119.0 (#1303, #1308; tag on `1478b8f1e`). On this machine, with
`RELAIS_DISK_FLOOR_GIB=400` for that one command: the dry run named the same two
checkouts as before the push and kept 76, each with its reason; `reclaim --yes`
freed 8.9 GiB in all, of which `CLIProxyAPI` and
`Cli-Proxy-API-Management-Center` 103,399,424 bytes, each with its `intent` and
`done` ledger lines. `repos clone CLIProxyAPI` brought it back in 20 s, clean,
its old HEAD an ancestor of the new one. The removal ran from the binary built at the tag, while the macOS release builds waited for a runner; brew installed the published 0.119.0 at 22:13 local, and its `repos` list agrees.

Not obtained: a later ticket of a cloned-back repository running (no programme
names either repository) and the `disk_low` count over three days after the
install; both go to a follow-up that the ticket's report hands to the fold. Also seen: an untracked `AGENTS.md` keeps 13
checkouts, and `go clean -cache` (10.9 GiB) is skipped while any `go` runs.
