+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# stop the 0.129.0 processes the rolled-back install left running

## Question


The install of v0.129.0 (fluent-ferry) was rolled back on 2026-12-29, but processes it started still run
the 0.129.0 image: a `relais coordinator daemon` (pid 78249, holds `~/.local/state/greenlift/greenlift.sock`)
and a `relais programme stranded --from-tick` pass (pid 81791). The pass reads the greenlift state, which
holds no claims, so it can take a live session's branch for stranded and try to push it.

## Look at

- `lsof -p <pid>`: a 0.129.0 process has a text file of 17610960 bytes and open files under
  `~/.local/state/greenlift`. Check this before stopping any pid; the pids above may be reused.
- `~/.local/state/greenlift/orchestrator/stranded.log`, for what the pass already tried.

## Answer looks like

No process runs the 0.129.0 image, the 0.125.0 coordinator and tick are untouched, and the Resolution
says whether the 0.129.0 pass pushed or merged anything.

## Resolution

gist: no 0.129.0 process was left to stop; its stranded pass pushed nothing, opened duro-app #309 and relais #1655, and a later tick model run merged #309.

Checked 2026-12-30 around 06:50 local time:

- pids 78249 and 81791 no longer exist, and no running `relais` process has a
  text file of 17610960 bytes. `lsof +D ~/.local/state/greenlift` lists no
  holder, and the greenlift directory has no socket. Nothing was stopped by
  this ticket.
- Left untouched: the `relais coordinator daemon` (pid 52712, started
  2026-12-25, holding `~/.local/state/relais/relais.sock`), the
  `relais-tick-loop` pair (pids 38389/38390), and the current stranded pass
  (pid 66730, started 06:41, running `/usr/local/bin/relais` at 18026504
  bytes, `relais 0.125.0+fabric.1`). Pid 52712's text file is 15768048
  bytes, the size of the 0.121.0 Cellar binary, which no longer exists on
  disk: it is older than 0.125.0, not 0.129.0.

What the 0.129.0 pass did. `orchestrator/stranded.pid` names pid 81791,
started 2026-12-29 23:38:52 local time. `stranded.log` holds that single pass
(`== 2026-12-29T22:38:52Z`), and `stranded.json` was last written at 00:00:11.

- Pushes: none landed. Six branches failed with `greengate land exit 1:
  refused` (decisions f169, duro-app feat/one-invitation, greenrack fold-f451,
  greenspotter fold-inland-lake, homelab t10 g2, relais
  docs/file-admission-ticket). The four "commits on this machine only"
  branches were left for a later pass or refused, because process 85179 was
  working inside greenrack f32's worktree. relais `prog/relais-modularise/fold-t39`
  is on origin, but GitHub's activity shows it was created on 2026-12-23. Its
  head `a2f5a6c85e` is not the local head.
- PRs opened, from `events.jsonl` `stranded_pr_opened`:
  - duro-app #309 (`prog/vertical-slices/still-fire-migrate-duro-app-to-slices`,
    head 593027cc1a) was opened at 22:42Z. Its owner session 3d8b2f96 had
    ended at 21:58Z, so it was not a live session's branch. Its plan was
    `status: done` with the implementation review recorded. At 22:56:28Z, tick
    model run f01ac46c fixed the PR body's mockup opt-out and merged it with
    `merge-when-green` (`--match-head-commit`) as d923ef69.
  - relais #1655 (`prog/follow-ups/fold-f192`, owner bee0fbd5, which ended
    2026-12-23) was opened at 22:57Z and closed unmerged at 2026-12-30
    01:19Z as superseded: main already carried its content.
- The pass merged nothing itself. Its PR open for relais
  `prog/fleet-orchestrator/fold-lithe-statue` failed, because the branch has
  no commits beyond main.
