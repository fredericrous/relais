+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["f200-repo-worktree-budget"]
repos = ["relais"]
+++
# A ticket's or event run's branch is pushed when its session ends

## Question

On 2026-12-16, 36 worktrees with no live session held commits on no remote:
17 open-ticket `prog/` branches, 10 fold or event-run branches, and 9 hand
branches. A session pushes at land and at a size handoff, and nowhere else.
A session that dies, is killed, runs out of budget or ends with no report
leaves its commits on one disk. No other node can relaunch it, and the
worktree can never be removed without stranding them.

f200 asks this for a HELD report (its question 2). Once f200 has answered,
should the drive, when it reads any ended launch or event run whose branch
has unpushed commits, push that branch itself (`greengate land --detach`,
no pull request) before anything else? That covers a session that ended
with no report, which cannot push for itself.

## Look at

- The ticket protocol in the `programme` skill (size handoff push) and
  f200's answer.
- The drive's launch-end step, and how a land's gate time counts against the
  pass.
- The 17 open-ticket branches with local-only commits on 2026-12-16: which
  launches ended them, and how.

## Answer looks like

- A Resolution saying who pushes and when, and what happens when the push
  gate fails (the ticket is held with the gate's reason, and the worktree
  stays).
- A test: a launch that ended with no report and one unpushed commit gets
  its branch pushed by the next pass, and the branch reads on origin.

## Resolution
gist: the drive pushes an ended ticket session's branch itself, one a pass, and a refused gate holds the ticket with its reason.

decided-by: agent (ADR-0080)

The drive pushes, in each pass right after it reads the launches and before
the stranded read, the frontier and any event run. For one open ticket whose
launch ended, with no session running, no process in its worktree, and commits
on neither the base nor `origin/prog/<slug>/<id>`, it runs
`greengate land --detach --json` there (5 minute wall, process group killed,
one attempt a pass, so a pass is delayed 5 minutes at worst and 36 stranded
branches drain in 36 passes). A success appends a `pushed` event. A refused or
timed-out gate appends `push_failed` with the gate's reason and prints
`held, push failed: <id>: <reason>`; the worktree stays, and the marker
`<orchestrator>/push-failed/<id>` holds the head for an hour (a new commit goes
at once; a reap clears it). A branch whose gate keeps failing stays on one disk.

- Plan: `docs/plans/2026-12-17-push-branch-at-session-end.md`. Code:
  `programme/reap/push.rs` and `cli/programme/drive.rs`.
- Tests: the drive's refused-gate test (one attempt a pass, two tickets,
  `push_failed` events, no marker on a dry run), push.rs (one commit lands on origin, a dirty tree keeps its files, a
  failed gate waits an hour for the same head, a live pid pushes nothing) and
  the drive test for an ended launch with one unpushed commit.
- Where the build differs from the plan, after the implementation review: a
  wall or spawn failure also writes the marker (a hung gate would otherwise
  take every pass's attempt), the marker is keyed `<slug>.<id>`, and an exit 0
  counts only when `git ls-remote` shows the head on origin.
- Follow-ups for the fold:
  - an interrupt cannot cancel a push in flight: `reap::Real` passes no cancel
    flag to `run_with_timeout`, so Ctrl-C waits out the 5 minute wall at worst;
  - the wall kill itself rests on `run_with_timeout`'s own tests;
  - a marker that cannot be written is named in the failure's reason, but a
    failed `rev-parse` or `lsof` skips the ticket silently;
  - `greengate land --detach --json` was not run here (no pull request is
    taken from its documented detached form).
