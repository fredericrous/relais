+++
type = "task"
mode = "afk"
status = "open"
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
