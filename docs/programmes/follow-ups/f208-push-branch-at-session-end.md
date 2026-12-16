+++
type = "task"
mode = "afk"
status = "open"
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
