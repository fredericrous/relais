---
status: active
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
- [ ] Phase 1 — the list and the clone: `crates/greenlift-programme/src/programme/repos.rs`, `crates/greenlift-programme/src/programme/repos/clone.rs`, `crates/greenlift-programme/src/programme/repos/tests.rs`, `crates/greenlift-programme/src/programme/mod.rs`
- [ ] Phase 2 — the drive, `launch`, `list`, `next`, `bump` and `check` use it, and the `repos` command: `crates/relais/src/cli/programme/repos.rs`, `crates/relais/src/cli/programme/drive/tick.rs`, `crates/relais/src/cli/programme/drive/start.rs`, `crates/relais/src/cli/programme/launch.rs`, `crates/greenlift-programme/src/programme/notify.rs`, `crates/relais/src/cli/programme/list.rs`, `crates/relais/src/cli/programme/next.rs`, `crates/relais/src/cli/programme/bump.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/greenlift-programme/src/programme/load.rs`, `crates/relais/tests/programme_repos.rs`
- [ ] Phase 3 — the two sources and their gates: `crates/greenlift-programme/src/programme/reclaim.rs`, `crates/greenlift-programme/src/programme/reclaim/repository.rs`, `crates/greenlift-programme/src/programme/reclaim/repository/tests.rs`, `crates/greenlift-programme/src/programme/reclaim/tests.rs`, `crates/relais/src/cli/programme/reclaim.rs`
- [ ] Phase 4 — docs and release note: `docs/SPEC.md`, `changes/repositories-cloned-on-demand.md`, `docs/programmes/fleet-orchestrator/t71-repositories-cloned-on-demand.md`
- [ ] Phase 5 — release, install, then the first real removal on this machine with `RELAIS_DISK_FLOOR_GIB` raised for that one command, and its clone back: `CHANGELOG.md`

## Decision log
- 2026-12-22 — build output goes before whole repositories, because it is
  where the space is (greenbelay 2.5 of 2.6 GiB, greengate 1.4 of 1.4) and
  putting it back costs one install. decided-by: agent (ADR-0080)
- 2026-12-22 — an absent repository is cloned when its origin moves, rather
  than read through a bare mirror, because every reader, claim key and session
  cwd then stays as it is. decided-by: agent (ADR-0080)
- 2026-12-22 — idle is 24 h, so one repository is removed and cloned at most
  once a day. decided-by: agent (ADR-0080)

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

## Outcome
<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=901cd5f66226 -->
