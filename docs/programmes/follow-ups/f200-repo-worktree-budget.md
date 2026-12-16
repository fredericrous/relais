+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A heavy repository's ticket worktrees stay under a disk budget

## Question

From 2026-12-13 22:36 to 2026-12-14 07:16 UTC, the drive of happier's
standing follow-ups map started 7 tickets (f05, f06, f08, f11, f12, f14,
f15). Each ran in its own worktree, and a happier worktree with its
`yarn install` done is 7.3 to 7.6 GB; without `node_modules` it is
0.45 GB. Two sessions gave up on `yarn install` (it timed out) and
symlinked `node_modules` to the f06 worktree's, which made `tsc` resolve
packages from another checkout (f14's report).

All 7 ended HELD: 5 on happier's Forgejo runner killed during
`yarn install` (PRs 37, 38, 39, 41, 42), 2 on a greenrack release (f08,
f11). t42 decided that "a HELD ticket keeps its worktree: a relaunch
continues there", and reap removes only a closed ticket's worktree, so
all 7 stayed. f08 and f11 were held without pushing their branches, so
the worktree was the only copy of their work, and no other node could
relaunch them.

Free disk fell under the 20 GiB floor (`disk_low` at 2026-12-16 10:55 UTC,
18.7 GB free). From then on no pass on the host started anything, for
any programme: rnd-ci-rollout's first ticket waited until 13 GB of Go
build cache was cleared by hand. `relais programme capacity` counts host
slots less the tickets in flight. It knows neither how big a repository's
worktree is nor how many held tickets still hold one.

How does the drive keep one repository's ticket worktrees from filling the
disk?

1. **A per-repository cap** on live ticket worktrees, those in flight
   plus those held, counted across every map that names the repository. A
   per-map cap would miss a ticket that reaches a heavy repository from
   another map's `repos`. Is the cap measured (the size of the repository's
   last ticket worktree, recorded at reap, set against the free space above
   the floor), declared (where: the repository's own config, since one map
   cannot speak for the others), or both? A pass that stops at the cap says
   so in its output and in `events.jsonl`.
2. **Does a HELD report push its branch first**, as a size handoff
   already does, so a worktree is never the only copy?
3. **What does a held ticket's worktree give back** once its branch is on
   origin and its tree is clean? Either the whole worktree (the launch
   protocol already rebuilds one from `origin/prog/<slug>/<id>`) or only its
   ignored dependency directories (`node_modules`, `target`, `.venv`). If so,
   after how long?

## Look at

- `relais programme capacity` and the drive's launch step; t42's
  Resolution (`fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk.md`)
  for the reap gates and the disk floor.
- `crates/greenlift-admission/src/workspace/reuse.rs`: `DETECTED_DEP_NAMES`
  already tells dependency directories apart.
- The held reports of the 7 happier sessions in
  `~/.local/state/relais/launches/` (`9d186c36`, `af243f86`, `73d452ae`,
  `8adfeb85`, `6f931030`, `02a0fed4`, `e1046c84`), and the `ticket_held`
  events for them in `orchestrator/events.jsonl`.
- An alternative for JS repositories, judged against the cap: an APFS clone
  (`cp -c`) of the live checkout's `node_modules` costs almost no disk,
  where a symlink broke module resolution.

## Answer looks like

- A test replays 2026-12-13: 7 ready tickets in one repository, a
  7 GB worktree footprint, and 27 GB free over a 20 GiB floor. The pass
  starts no more tickets than the headroom holds, and it records why.
- A held ticket's branch is on origin when its report is written.
- A held ticket whose branch is pushed and whose tree is clean no longer
  holds its dependency directories, or its worktree, past the chosen
  delay.

## Resolution
