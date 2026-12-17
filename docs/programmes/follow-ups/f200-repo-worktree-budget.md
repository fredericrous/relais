+++
type = "task"
mode = "afk"
status = "closed"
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

gist: a measured per-repository worktree budget clamps each pass, a HELD report pushes its branch first, and a held worktree gives back its ignored dependency directories a day after its session ends.

1. **Cap.** The cap is measured, not declared, and it applies per repository
   across every map, keyed by the claim `repo_key`. The footprint is the
   largest of the last 5 full ticket-worktree sizes (`tree_bytes`) in
   `<state>/orchestrator/footprints.json`. A size is taken at three points:
   - when a session ends, once per session, which closes the cold start of
     2026-12-13;
   - at a closed ticket's reap;
   - before a give-back.

   A pass starts at most `(free - floor) / footprint - in_flight` of the
   repository's ready tickets. `in_flight` counts the running launches of
   every map of the repository, and each one reserves a whole footprint.
   - It is a clamp after `relais programme capacity`, not a second capacity
     source.
   - Only the admissible demand is published, so standing maps do not
     yield to a blocked map (ADR-0017).
   - With no footprint, the budget is off.
   - A capped pass prints `worktree budget: <repo> allows N more (...)`.
     Its `pass.log` capacity line gains `budget=N|off`. It appends one
     `worktree_budget` event per episode.

   A declared cap was rejected: no single file is true for every map of a
   repository. An APFS clone (`cp -c`) was rejected too:
   - it is macOS-only;
   - it is right only when the lockfile matches the live checkout's;
   - its blocks become real as soon as `yarn install` writes them.
2. **Push before HELD: yes.** The launch brief and the skill's "Held, not
   failed" section tell the session to commit and
   `git push origin prog/<slug>/<id>` before `HELD`. `ticket_held` gains
   `pushed` (a lower bound: the ref as last fetched), and an unpushed hold
   prints the `git -C <worktree> push` to run.
3. **Give-back: the dependency directories only, after 24 h.** The
   worktree stays, so t42's "a HELD ticket keeps its worktree" stands. The
   pass gives back `node_modules`, `target` and `.venv` within 3 levels.
   - It takes real directories only, never symlinks, and only those that
     `git check-ignore` exits 0 on.
   - It needs a clean tree, no process inside, and HEAD equal to
     `origin/prog/<slug>/<id>`.
   - Each directory is renamed into the private git dir and then deleted,
     so an interrupt leaves no half tree.
   - A marker keeps the shrunk size out of the footprint until the next
     install.
   - The give-back runs under the floor too.
- Plan: `docs/plans/2026-12-16-repo-worktree-budget.md`. Code:
  `programme/worktree_budget.rs`, `programme/reap/give_back.rs`, and
  `cli/programme/drive.rs`.
- Tests:
  - the 2026-12-13 replay (7 ready, 7 GB, 27 GB over 20 GiB: 0 started, one
    event);
  - 45 GB with 1 session in flight admits 2;
  - the cold start from an ended session;
  - give-back gates on real repositories.
- Follow-ups for the fold:
  - `relais programme launch` does not check the budget, so a held event's
    relaunch bypasses the clamp;
  - the standalone `relais programme reap` does not give back;
  - the weekly measure of `worktree_budget` episodes, `disk_low` events and
    `pushed: false` holds;
  - the id `f200` is also used by `prog/follow-ups/f171-held-f200`
    (`f200-rnd-ci-never-posts-push-gate`), so renumber it;
  - a settle test for `ticket_held.pushed` and the `held, unpushed` line
    (only `pushed()` itself is tested);
  - a corrupt `footprints.json` is moved aside only by a reap's `record`:
    until one runs, each drive pass warns and measures nothing.

  The worktree-cleanup session's f206 and f208 build on decisions 2 and 3.

