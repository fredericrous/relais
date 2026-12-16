+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["f200-repo-worktree-budget"]
repos = ["relais"]
+++
# Remove a worktree once removing it loses nothing

## Question

On 2026-12-16 the host held 143 linked worktrees across 21 repositories, of
which 109 had no live session and no process inside. 55 of those were clean,
with HEAD on a remote ref: removing them lost nothing, since
`git worktree remove` keeps the local branch and a relaunch already rebuilds a
ticket's worktree from `origin/prog/<slug>/<id>`. No tool removed them.
`reap` removes only a closed ticket's worktree whose work is on
`origin/<base>`, and the hand `sweep.py` only a worktree whose PR merged and
was released. Both require the work to be on the base branch. A worktree on an
open PR, a held or dead ticket, or a fold run never gets there.

f108 and f107 were closed with no code change because each asked about a
closed ticket only. f108's reopen trigger, a disk-floor stop caused by other
repositories' worktrees, fired on 2026-12-14 and 2026-12-16 (`disk_low` in
`orchestrator/events.jsonl`). It went unseen because a prose reopen trigger
has no watcher.

f200 decides the case of a held ticket (its question 3). This ticket asks
the general rule once f200 has answered: should `reap` remove any worktree
that meets all of these?

- the tree is clean (ignoring untracked generated `AGENTS.md`/`CLAUDE.md`, as
  `sweep.py` does);
- HEAD is reachable from a remote-tracking ref after `git fetch --prune`;
- no live claim, no session seen within the idle guard, no process with its
  cwd inside;
- HEAD has not moved for the idle guard (30 min, as in `sweep.py`).

The rule applies whether or not the ticket is closed, the PR merged, or the
branch is a ticket branch at all. Before the removal, every ignored file that
is not a dependency or build directory (`.env*`, `*.local.*`) is copied to
the state directory.

## Look at

- `crates/relais/src/programme/reap.rs`: the gates and the `removed.jsonl`
  and `removing.jsonl` records shared with `sweep.py`.
- `~/.claude/skills/worktree-sweep/sweep.py`: its content gate and PR gates.
  It lives in greenharness/skills, so a change to it is filed there, not
  made here.
- f108's and f107's Resolutions, and f200's answer once it lands.
- The 2026-12-16 hand run: `/tmp/wtclean/reduce.py` and `reduce.log` on the
  host, while they last.

## Answer looks like

- A Resolution that states the rule, its gates, and how it shares them with
  `sweep.py` without a second copy drifting (t42's concern).
- A test: a clean worktree on a pushed `prog/` branch of an open ticket, with
  no claim and an idle HEAD, is removed; its local branch remains; a
  worktree with a process inside, a live claim or a moved HEAD is kept.
- The same rule filed for `sweep.py` in greenharness/skills, or the reason
  it is not needed.

## Resolution
