+++
type = "task"
mode = "afk"
status = "closed"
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

gist: the drive removes an open ticket's worktree once it is clean, idle 30 min, unclaimed, process-free and pushed to its own `origin/<branch>`, after copying its ignored non-dependency files.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f206-lossless-worktree-removal-rule.md

The rule, one gate list, in order (a failed gate keeps; an unreadable probe is UNKNOWN and keeps):

1. the ticket runs no launch and holds no live claim (the drive filters the
   candidates; an unreadable claim store keeps everything);
2. not locked, no `.no-sweep`, its own top level, a clean tree (untracked
   root `AGENTS.md` / `CLAUDE.md` do not count), no process cwd inside;
3. no Claude transcript for the path written within 30 minutes;
4. HEAD's reflog unmoved for 30 minutes (`sweep.py`'s MIN_IDLE_MINUTES);
5. HEAD reachable from `origin/<its own branch>` after one `git fetch --prune`.

Then: ignored files outside `node_modules`, `target`, `.venv`, `dist`,
`build`, `.next`, `__pycache__` are copied to `<state>/removed-files/<branch>-<head8>/`
(through `.partial`, 256 MiB cap; a failed copy keeps the worktree), the cheap
gates run again, the generated `AGENTS.md` / `CLAUDE.md` are dropped, and
`git worktree remove` runs without `--force`. The local branch stays; a
relaunch rebuilds from `origin/prog/<slug>/<id>`. Records go to `sweep.py`'s
`removed.jsonl` / `removing.jsonl` with `by = relais-lossless`.

Sharing with `sweep.py` (t42's concern): one code path inside relais
(`reap::common_gates` and `remove_recorded` serve t42's reap and this rule),
and the records are `sweep.py`'s own files. The gate list above is the one spec;
`sweep.py` lives in greenharness/skills and is not edited here: filed for it as
an inbox line (below).

Scope: the pass covers `prog/<slug>/<id>` worktrees of the map it drives. The
gates do not read the branch name, so non-ticket branches and other
repositories need only a wider candidate list: a follow-up.

Records keep `sweep.py`'s order (`removed.jsonl`, then `removing.jsonl`, then
git), shared with t42, so a refused removal leaves a `removed` line that the
pass's `cleared` line on `removing.jsonl` does not retract: a known gap, filed
below. Before the removal the pass re-reads the claim store and the running
launches, the process table, the tree, HEAD and its reflog age, and the ignored
files (a file written after the copy keeps the worktree).

Code: `crates/greenlift-programme/src/programme/reap/lossless.rs`, `reap.rs`,
`crates/relais/src/cli/programme/drive.rs` (`remove_lossless`). Tests, on real
temporary repositories: removal with the branch kept and `.env` copied but not
`node_modules`; dry run; non-candidate; unpushed; dirty (generated
`AGENTS.md`/`CLAUDE.md` are not); process inside and unreadable `lsof`; failed
fetch; HEAD 29 vs 31 minutes; recent transcript; `.no-sweep`; locked; claimed
during the pass; ignored file written after the copy; failed copy (a failed copy is a `Failed` verdict, so the pass fails); a
hand-written untracked `AGENTS.md` is copied before it is dropped. Not tested
here: the drive's own candidate filter (claim store, running set). Plan:
`docs/plans/2026-12-17-lossless-worktree-removal-rule.md`.

Follow-ups for the fold:
- widen the candidate list to non-ticket branches and every repository;
- prune `<state>/removed-files/`;
- `removed.jsonl` is written before the removal, so a refused removal leaves
  a false `removed` line (t42's order, now shared): write it after exit 0;
- a drive-level test of the candidate filter, and a re-read of the running set
  (the recheck re-reads claims only; a launch starts after the pass's reap step);
- the removed line should name its copy path, and the copy should poll the
  interrupt flag between files;
- the same rule for `sweep.py` in greenharness/skills (remote-ref gate with no
  base requirement; copy ignored files first);
- the standalone `relais programme reap` does not run the lossless pass;
- first live pass: record the dry-run and removed counts against the 55 kept
  worktrees of 2026-12-16.
