+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Repositories are cloned when a ticket needs them and removed when idle

## Question

Every repository stays checked out on the machine for good, so checkouts,
their dependencies and their build output take the space ticket sessions
need. From 2026-12-19 to 2026-12-22 the tick opened a `disk_low` episode
about 15 times and started nothing during each one. The person asked for
"a way to not have all projects at the same time on the machine" and chose
clone on demand on 2026-12-22.

How does relais keep only the repositories in use on disk, without losing
work and without losing sight of the programmes of an absent repository?

What the person decided:

1. relais keeps a list of every repository it may need, with its origin.
2. A repository a ticket needs is cloned before the ticket's session starts.
3. An idle repository is removed only when it has no uncommitted, unpushed
   or stashed work, and no ignored file that cannot be rebuilt, such as
   `.env`.

What this ticket settles:

- **Absent is not gone.** `load::repositories` lists the directories on
  disk, and `drive --all`, `list`, `next`, `bump`, `reap` and `reclaim` read
  their programmes from it. A removed repository must still be driven: its
  maps are read from origin, or it is cloned when its frontier may have
  moved. Removing one before this works silently stops its programmes.
- **What proves work is safe.** `git log --branches --not --remotes` reports
  hundreds of commits in repositories whose branches were squash-merged and
  deleted on origin (homelab 308, greengate 570 on 2026-12-22), so it cannot
  be the only test. Any probe that cannot answer keeps the repository.
- **What else holds a repository**: a linked worktree, a live claim or
  session, a process inside, an open pull request's branch, unfiled lines in
  `.git/greenharness/inbox.md`, a repository with no remote, a symlink
  (`duro-design-system` points at `greenrack`), and local git config or hooks
  that a fresh clone would lack.
- **When it runs**: under the floor, as a `reclaim` source, least recently
  used first, stopping at the target; and whether rebuildable output of an
  idle repository goes before the whole repository.
- **The clone**: where the credentials and mTLS for git.daddyshome.fr come
  from, the hooks a checkout needs, and that a clone which would cross the
  floor does not start.

## Look at

- `crates/greenlift-programme/src/programme/load.rs`: `repositories`,
  `repositories_with_programmes`, `checkout_named`; ticket f359 of decisions
  follow-ups (PR #1274) changes the last one.
- `crates/greenlift-programme/src/programme/reclaim.rs`, `reap/lossless.rs`,
  `disk_floor.rs`, `worktree_budget.rs`.
- `crates/relais/src/cli/programme/drive/tick.rs`, `launch.rs`.
- [t48](t48-tick-reclaims-disk-to-floor.md): the allowlist, the never list
  and the removal ledger.
- Before-count: 15 `disk_low` episodes from 2026-12-19 14:53Z to 2026-12-22
  15:02Z in `~/.local/state/relais/orchestrator/events.jsonl`.
- Sizes on 2026-12-22, blocks not shared with another file (a floor for what
  removal frees): website-builder 4.3 GiB, homelab 3.5, greenbelay 2.1,
  greengate 1.3, greenrack 1.1, trade-agents 1.0; happier at least 5.0 (its
  scan did not finish). `du` overstates: pnpm hard-links and APFS clones
  share blocks.

## Answer looks like

A merged and released change with: the repository list; the clone step before
a launch; the removal source with its gates, a dry run and a ledger line per
removal. Tests cover each gate keeping a repository, an absent repository's
ready ticket still being started, and a failed clone holding only its own
ticket. A Resolution records the first real removal on this machine, the
bytes it freed, and a later ticket of that repository running after its clone.

## Resolution

gist: shipped in v0.119.0 (#1303, #1308); the first real removal on this machine took `CLIProxyAPI` and `Cli-Proxy-API-Management-Center` (103,399,424 bytes freed by the two), and `repos clone CLIProxyAPI` brought one back in 20 s.

- **Release:** #1303 (the change) and #1308 (v0.119.0) merged; tag `v0.119.0` on `1478b8f1e`. Main's CI passed on the three platforms for that commit after macOS was rerun twice ("not acquired by Runner").
- **Dry run**, 2026-12-23 at about 21:05 local, with the v0.119.0 binary built from the tag (the macOS release build was still waiting for a runner) and `RELAIS_DISK_FLOOR_GIB=400` for that command only, root `~/Developer/Perso`: 4 `worktree-target`, 5 `tool-cache`, 13 `repo-output` and 2 `repository` would be freed (31.8 GiB estimated), 76 checkouts kept, each with its reason, in 4 min 40 s. The largest reasons: used under 24 h ago (14), an untracked `AGENTS.md` (13), a ticket in flight or ready (13), a process inside (2), no origin (2).
- **The real run**, `reclaim --yes` with the same floor: `relais programme reclaim` freed 8.9 GiB by its count (`df` on the data volume: 8.08 GiB more free, 98,464,964 to 106,937,512 KiB). `go clean -cache` was kept (`go is running`) and `brew cleanup -s` failed (exit 1; the ledger keeps no stderr, so the cause is not known). The command exited 1, as it must when the raised target is not reached. Of the 13 build outputs the dry run named, 10 went; `application-landscape`'s was kept (`pid 65999 is using it`), and `website-builder` and `social-planner` were used between the two runs, so no build output of theirs was touched. The 4 worktree targets and the other tool caches went. The two checkouts, both clean, unmodified third-party clones behind origin by 1497 and 246 commits, are recorded in `~/.local/state/relais/orchestrator/reclaimed.jsonl` with their `intent` and `done` lines:
  - `Cli-Proxy-API-Management-Center`: estimate 38,735,872, freed 17,166,336 bytes (20:14:48Z);
  - `CLIProxyAPI`: estimate 112,709,632, freed 86,233,088 bytes (20:14:56Z).
- **The list:** `relais programme repos` showed both as `removed` before the clone back with their origin and the clone command; `repos.json` holds the removed one's head, size and its one config line (`branch.main.rebase`).
- **The clone back:** `relais programme repos clone CLIProxyAPI --root ~/Developer/Perso` exited 0 in 20 s; `main` tracks `origin/main`, the status is clean, and the old HEAD `0f96f568e` is an ancestor of the new one, so no commit of it was lost; before its removal the checkout had no stash, no change and no ignored file, and the gates found no commit missing from origin. `Cli-Proxy-API-Management-Center` stays removed until something needs it.
- **Not observed here:** a later ticket of a cloned-back repository running. No programme names either removed repository, and every repository that has one was kept by its own gates; the binary test in `crates/relais/tests/programme_repos.rs` covers a removed repository's ready ticket being cloned and started. The before-count of 15 `disk_low` episodes is compared over the three days after the install (2026-12-23 22:13 local) by a follow-up that this ticket's report hands to the fold, with that observation.
- **Install:** `brew upgrade fredericrous/tap/relais` put 0.119.0 on this machine at 22:13 local, once the release's macOS builds got a runner; the installed `relais programme repos` lists `CLIProxyAPI` present and `Cli-Proxy-API-Management-Center` removed.
- **Later ticket of a cloned-back repository** (2026-12-27, [pearly-star](pearly-star-count-disk-low-episodes-after-the-0-119-0-instal.md)): none yet. No ticket of `CLIProxyAPI` or `Cli-Proxy-API-Management-Center` has started since the clone; no event names either and no map lists either in a ticket's `repos`. Over the same window, 0 `disk_low` events after the install against the before-count of 15, with no reclaim after the manual run.
- **Later ticket of a cloned-back repository** (2026-12-27, about 11:50Z, [dual-condor](dual-condor-record-a-cloned-back-repository-s-first-ticket.md)): none yet. No ticket in any map under `~/Developer/Perso` lists `CLIProxyAPI` or `Cli-Proxy-API-Management-Center` in `repos`; the one event naming `CLIProxyAPI` is a homelab-offload ticket title from 2026-12-13, before the removal; `reclaimed.jsonl` holds only the removals of 2026-12-23; `Cli-Proxy-API-Management-Center` is still removed.
