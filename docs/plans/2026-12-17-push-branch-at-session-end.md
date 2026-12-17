---
status: open
branch: prog/follow-ups/f208-push-branch-at-session-end
repos: [relais]
ticket: relais:follow-ups/f208-push-branch-at-session-end
---
# The drive pushes the branch of an ended ticket session

## Goal

On 2026-12-16, 36 worktrees with no live session held commits on no remote.
A session pushes at land and at a size handoff; one that dies, is killed, runs
out of budget or ends with no report leaves its commits on one disk, so no
other node can relaunch it and the worktree can never be removed. f200 made a
HELD report push first. A session that ended with no report cannot push for
itself, so the drive does it.

## Decision

The drive pushes. In each pass, right after it reads the launches and before
the stranded read, the frontier and any event run, it takes each open ticket
whose launch ended and that has no session running, finds its worktree
(`prog/<slug>/<id>`), and when the branch holds commits that are not on
`origin/prog/<slug>/<id>` (and not on the base), runs `greengate land --detach
--json` in that worktree. No pull request opens.

- **Gate time.** One push is bounded by a 20 minute wall, and a pass pushes at
  most 3 branches; the rest wait for the next pass, where they still read
  unpushed. A dry run pushes nothing.
- **Gate failure.** The ticket is held with the gate's reason: a
  `push_failed` line (ticket, head, reason) goes to `events.jsonl`, the pass
  says `held, unpushed: <id>: <reason>`, and the worktree stays. The same head
  is not pushed again (a marker in the orchestrator directory names it); a new
  commit on the branch tries again.
- **No worktree, a dirty tree, an unreadable git:** nothing is pushed and
  nothing is said beyond the existing lines. Uncommitted work is not committed.

## Steps

1. `greenlift-programme` `reap/give_back.rs`: `push_ended(runner, repo_dir,
   slug, id)` returning `Pushed | Nothing | Failed(reason)`, built on
   `worktree_of` and a new `unpushed_commits` probe.
2. `relais` `cli/programme/drive.rs`: `Pass::push_ended_branches`, called from
   `steps` after `read_launches`; marker and `push_failed` event.
3. Skill and docs: the `programme` skill's "Held, not failed" and the drive
   bullet say the drive pushes an ended session's branch.

## Verification

- give_back test: a worktree with one unpushed commit and a stub gate that
  pushes; afterwards `origin/prog/<slug>/<id>` equals HEAD. A failing gate
  returns its reason and the same head is not retried.
- drive test: an ended launch with no report and one unpushed commit; one pass
  leaves the branch on a bare origin.
- `cargo test -p relais -p greenlift-programme`, clippy, fmt.
