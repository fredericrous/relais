+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

2026-12-23, stopped mid-phase 5 for a restart of the Mac, asked by the person.

- **Done:** plan phases 1 to 4 merged in #1303 (merge commit `c7bba1ac1`). Main's CI was green on the three platforms at `20faf8667`, which contains it.
- **Underway:** release v0.119.0, PR #1308, branch `chore/release-v0.119.0`, worktree `relais-wt-rel119`. Its head `d4f310f3b` is local only; the remote branch still has the older `107b5f397`. `d4f310f3b` adds the slots page note to the changelog. The tag does not exist yet.
- **Not started:** the install of 0.119.0, the first real removal, the clone back, a later ticket running after the clone, the Resolution.

Next, in order:

1. In `relais-wt-rel119`: fetch, rebase if main moved and run `amont changelog collect 0.119.0` again for new fragments. Run `greengate rehearse --stop` after a commit and before the land: a land that follows the commit's own rehearsal can wait three hours for a slot. Then `amont land --detach --force --json`.
2. `greengate ship 1308 --wait 540`. Tag the merge commit on main, never the branch commit, then `amont land --tag v0.119.0`. The release needs the three platform tests green on main for that commit; rerun macOS if no runner took it.
3. Install 0.119.0. Run `relais programme reclaim` dry, then with `--yes`, with `RELAIS_DISK_FLOOR_GIB` raised for that command only. An earlier dry run at 400 GiB named `CLIProxyAPI` and `Cli-Proxy-API-Management-Center`.
4. `relais programme repos clone <name>`, then a later ticket of that repository. No ticket names those two repositories today.
5. Close this ticket and the plan (phase 5, Outcome). Remove both worktrees, the local tag `t71-prerebase`, and `~/.cache/t71`.
