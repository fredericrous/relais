+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The tick removes finished worktrees and starts nothing on a full disk

## Question

Every ticket session makes its own worktree, and a Rust one builds its own
`target/` (1–2.5 GB, one at 11 GB). Nothing removes them: the only cleanup
is the `worktree-sweep` skill, run by hand, last on 2026-12-11 19:18. On the
night of 2026-12-11 the tick started about 60 sessions; by 2026-12-12 there
were about 140 linked worktrees (decisions 52, duro-design-system 17,
greenrack 17, relais 15, greenbelay 15) and the disk filled: free space read
28 GB, then a command failed with ENOSPC minutes later, which fits several
parallel cargo builds and push rehearsals peaking at once. A full disk
breaks sessions mid-push and stops the tick from writing its own state.

How does the tick (a) remove a ticket's worktree once its work is on
origin, (b) catch the worktrees that path misses, and (c) refuse to start
work when the disk is low, all deterministically and never losing work?

The deletion rules already exist and are proven; reuse them, do not invent
new ones. `~/.claude/skills/worktree-sweep/sweep.py` removes a worktree only
when its HEAD (or tree) is on `origin/<base>`, or its PR is merged (and, for
a repo that ships on `v*` tags, released); a forge it cannot reach is
UNKNOWN and never removes; a live Claude session inside it is HOLD; it never
passes `--force`; it stops processes left running from a removed worktree.

The three parts:

1. **At fold time.** When the drive folds a `DONE <PR>` event, it knows the
   ticket's branch `prog/<slug>/<id>` and its worktree. Once the PR reads
   merged, it removes that worktree under the same gates. A `HELD` ticket
   keeps its worktree: a relaunch continues there.

   Measured on the 2026-12-12 hand sweep: of 136 held worktrees (40 GB),
   85 were held as "PR merged, awaiting a release tag", yet the ones
   checked had their HEAD already on `origin/main` and a clean tree. They
   missed the content gate only because their HEAD had moved under 24 h
   ago (`MIN_IDLE_HOURS`), the guard against a worktree a task has just
   created. At fold time the drive knows the session has ended, so that
   guard (and the release gate, which is about deployment, not about
   losing work) should not keep a finished ticket's worktree. Say in the
   Resolution whether the hand sweep's own gate should change too.
2. **On a schedule.** About once an hour, the tick runs the full sweep
   (`sweep.py --apply`, or a relais-native port of its gates) for what (1)
   misses: hand-made worktrees, `/tmp` leftovers, abandoned branches.
3. **A disk floor.** Below a free-space floor (default 20 GB, configurable),
   a pass claims and launches nothing and runs no event model runs; it
   triggers the sweep, and pages once (`<state>/orchestrator/events.jsonl`,
   the file the notifier reads) until space is back above the floor.

## Look at

- `~/.claude/skills/worktree-sweep/SKILL.md` and `sweep.py`: the gates,
  `removed.jsonl`, `removing.jsonl`, the process stop, UNKNOWN handling.
- `crates/relais/src/cli/programme/drive.rs` and the event fold path: where
  a `DONE` is turned into an event and the launch is ended.
- `crates/relais/src/programme/launch.rs`: where a launch records its
  worktree and branch.
- The tick entry (`relais programme tick`) and `relais orchestrator`
  stop/start: where a pass decides to start nothing.
- [t36](t36-rearm-given-up-events.md): how the drive treats a failure that is
  the environment's, not the ticket's. A launch that fails on ENOSPC should
  not spend an attempt either.
- Memory note: the tick runs as `~/.local/bin/relais-tick-loop` in a herdr
  pane, not from launchd (Local Network privacy).

## Answer looks like

- A merged ticket's worktree is gone within one pass of its fold, logged
  with path, branch and PR; a held or unmerged one is kept.
- The hourly sweep runs from the tick and its removals land in the same log
  as the hand sweep's.
- With free space under the floor, `relais programme tick --dry-run` says
  it starts nothing and why; a real pass pages once, sweeps, and resumes on
  its own when space comes back.
- Tests: a merged-PR worktree is removed; an UNKNOWN forge answer, a dirty
  tree, an unpushed commit and a live session each keep it; the floor
  blocks launches and lifts.
- The Resolution states how much the first real run freed.

## Resolution

gist: the drive pass removes a closed ticket's worktree once its work is on origin, the tick runs the hand sweep hourly, and a 20 GiB free-space floor stops launches and pages once.

- Fold time: every pass (and `relais programme reap [<slug> | --all] [--dry-run] [--json]`) removes the `prog/<slug>/<id>` worktree of a ticket that reads closed with no session at work, under sweep.py's content and local gates: clean tree, HEAD on `origin/<base>` or its content squash-merged, no process with its cwd inside, a fetch that answered; never `--force`. An UNKNOWN probe keeps it. A `HELD` ticket is open, so its worktree stays. Removals use sweep.py's own `removing.jsonl` and `removed.jsonl`, so its process stop sees them (`crates/relais/src/programme/reap.rs`).
- Hourly: the tick runs `reap --all`, then starts `sweep.py --apply` detached (every 10 minutes while the disk is low), logging to `<state>/orchestrator/sweep.log` (`sweep_spawn.rs`).
- Floor: `RELAIS_DISK_FLOOR_GIB` (default 20). Under it a pass reads launches (ended claims are freed), reaps, then claims and launches nothing and runs no event model run; the tick resumes no dead session and pages `disk_low` once per episode (`disk_floor.rs`, notifier arm).
- Does the hand sweep's own gate change? Yes, in `sweep.py` (not in this repository): a worktree whose branch is `prog/*` with a closed ticket should skip `MIN_IDLE_HOURS`; 85 of the 136 held worktrees on 2026-12-12 were held only by it. Filed as a follow-up.
- Follow-ups: a launch that fails on ENOSPC keeps its attempt (t36's shape); multi-repo tickets' worktrees in other repositories are left to the hourly sweep.
- First real run: recorded in a follow-up docs PR after the merge (plan phase 5); on 2026-12-12 the disk read 10 GiB free with the floor at 20.
