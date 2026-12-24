+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A drive pass survives a worktree removed while it reads

## Question

Filed by the fold of [t62](t62-reap-log-read-after-live-tick.md). On
2026-12-22/23 a drive pass failed for a whole programme when a worktree it
was reading was removed mid-pass, with `git failed in …: spawn: No such
file or directory`. Seen on `relais/follow-ups`, `relais/homelab-offload`
and `greenbelay/follow-ups`. Which read spawns git with a vanished
directory as its cwd, and how does the pass skip that one worktree (as
gone) and drive the rest of the programme?

## Look at

- The tick's pass log for those three programmes around 2026-12-22T23:00Z
  to 2026-12-23T01:00Z.
- Where a pass spawns git with a worktree as `current_dir` (claims, board
  and launches reads in `greenlift-programme` and `cli/programme`).
- [t68](t68-pass-reads-have-a-deadline.md) and
  [t69](t69-killed-probe-leaves-no-git.md), the other open pass-read faults.

## Answer looks like

A merged change with a test where the worktree directory is deleted
between listing and reading, the pass still driving the programme's other
tickets, and a Resolution naming the read that failed.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/bare-farm-pass-survives-removed-worktree.md

gist: a drive pass runs from the main checkout, so a ticket worktree removed after the listing no longer fails its programme.

- **The read that failed.** `claim_target_read` (`claim_cli.rs`), the first
  read of a pass, ran `git rev-parse --git-common-dir` (`main_checkout`) with
  the programme directory of a ticket's worktree as its cwd. The tick's pane
  said `relais/follow-ups: drive failed: programme: git failed in
  …/relais-wt-f179/docs/programmes/follow-ups: spawn: No such file or
  directory`; the same for `relais-wt-t64` (homelab-offload) and
  `greenbelay-wt-t100` (greenbelay follow-ups). The lines are kept in the
  transcript of session d270da56; `pass.log` never had them, because the
  failure came before the pass knew its log.
- **Why that directory.** `drive --all` lists every map first, then runs the
  passes one after another. A map with newer work in a ticket's worktree was
  listed at that worktree's path. The ticket merged and its worktree was removed
  before the pass's turn.
- **The fix.** A pass is given the main checkout's directory. The path served
  only to find the main checkout, so no pass reads a different map. A worktree
  removed during the listing itself is skipped, or its map is read as the main
  checkout resolves it. `reap --all` had the same window and has the same fix. A
  copy still on disk that cannot be read is still reported.
- **Also fixed**, the same read: a map origin holds and the main checkout's disk
  lacks failed its drive (`blue-factory/follow-ups`, 2026-12-13).
- **Tests** (`crates/relais/tests/programme_repos.rs`): a `git` wrapper removes
  the worktree at one chosen call, and the pass still launches `t1`. Five of the
  nine new tests failed before the fix, one with the pane's exact error.
- Plan: [2026-12-24-drive-pass-survives-removed-worktree.md](../../plans/2026-12-24-drive-pass-survives-removed-worktree.md)
