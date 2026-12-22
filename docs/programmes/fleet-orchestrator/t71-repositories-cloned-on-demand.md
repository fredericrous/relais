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
