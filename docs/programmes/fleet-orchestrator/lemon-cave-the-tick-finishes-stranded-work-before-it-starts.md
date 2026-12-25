+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The tick finishes stranded work before it starts a ticket

## Question

Work that is already done often stops short of main once its session ends,
while the tick keeps starting new tickets. Each stranded piece holds a
worktree (disk), sometimes a claim, and a change the factory already paid
for. The person asked on 2026-12-24 that finishing this work go ahead of
starting new work.

Measured in relais alone on 2026-12-24 around 05:20 CET:

- **A green PR that nobody merges.** #1310 (`chore/cli-probe-skips-docs`)
  was green and `CLEAN` for 13 h after its session ended. Its handoff line
  in the inbox asked the person for a `greengate trust`, but nothing paged
  it. That PR is the fix for the cli-probe running on docs-only pushes,
  which was slowing every fold meanwhile. #1342 (fold, owner gone) and
  #1219 (f218, owner gone 4 days) were green too. #1312 and #1287 had only
  a `CANCELLED` check, which is the usual `macos-latest` "not acquired by
  Runner" case. #1236 (t45) had been red for 5 days.
- **A pushed branch with no PR.** About 40 branches on origin are ahead of
  `main` and never had a PR, 23 of them updated in the last 14 days. Most
  are fold and docs branches (`docs/fold-*`, `prog/follow-ups/fold-*`).
  Some of them carry work that landed under another branch name, so the
  commit count alone does not say a branch is stranded.
- **A worktree whose work was never pushed.** Commits on no remote ref,
  from sessions the board reads as `gone`: `/tmp/fold-t39` (1 commit, 10 h),
  `relais-fold-f217` (1, 4 days), `relais-wt-admission-ticket` (1, 13 h),
  `relais-wt-f218` (6, 4 days), `relais-wt-t72` (2). `/private/tmp/bq-tree`
  has 7 uncommitted files and no owner on the board.

What already exists, and what it misses:

- t46 (closed) turns an open ticket's `prog/<slug>/<id>` branch, with no
  live claim for 24 h, into one `ended` event for a model run. It does not
  see `chore/`, `docs/` or `fix/` branches from hand sessions and folds,
  worktrees with unpushed commits, or a green PR, which needs no model at
  all.
- t47 (open, held on an install) measures the 2026-12-14 backlog; f269
  (open) asks for one view of held tickets with an open PR; f208 (closed)
  pushes a ticket's branch when its session ends; t42 (closed) reaps merged
  worktrees.

How is it built? Open points:

- **Classes, and what the pass does with each.** In particular:
  - green, head contains the base, no hold → merge, under merge-when-green's
    rules (the push already passed implementation review);
  - green but behind the base → rebase, `amont land`, merge; a conflict
    becomes t46's event;
  - red → t46's event, with no 24 h wait once the owner is gone;
  - pushed, no PR, patch not in main → open the PR, then as above;
  - patch already in main (`git cherry`, or the same tree) → report it, never
    delete a remote branch without the person;
  - unpushed commits under a gone owner → push the branch (f208's rule,
    extended to hand sessions), then as above;
  - uncommitted files under a gone owner → hold and page once; never commit
    another session's files.
- **The owner signal.** Gone per the board (`greenbelay board --json`,
  `owner` and its liveness), not branch age. A live owner is never touched.
- **A hold that says why.** A PR waiting on the person (such as #1310's
  `greengate trust`) needs a hold the pass can read (a `held:` line in the
  PR body or the ticket's Handoff), paged once through `notify`, so it is
  neither merged nor left silent.
- **Order and the cap.** A merge, opening a PR, a push or a reap needs no
  ticket session and runs on every pass. A salvage that needs a session (a
  rebase conflict, a red PR) goes first in umber-mirror's order and counts
  against its session cap for the host.
- **Reach.** Every repository the tick drives (`relais programme list`),
  not only relais, and the GitHub and Forgejo remotes alike.
- Whether f269's listing becomes this pass's dry run (`--dry-run --json`).

## Look at

- `Pass::read_stranded` (t46) and `branch_is_merged`, the reap pass (t42),
  f208's push at session end, and `relais programme reap`.
- `greenbelay board --json` for the owner and its liveness.
- The `merge-when-green` skill and `greengate ship` (what a deterministic
  merge must check: head contains base, every check judged, `merge-after:`).
- `~/.claude/skills/worktree-sweep/sweep.py` (what it already proves before
  a removal).

## Answer looks like

1. Fixture tests, one per class above: a green PR whose owner is gone is
   merged; a green one behind main is rebased and landed; a pushed branch
   with no PR gets one; a branch whose patch is in main is reported, not
   deleted; unpushed commits are pushed; uncommitted files are held and
   paged once; a live owner's work is untouched.
2. `events.jsonl` records each action (`stranded_merged`,
   `stranded_pr_opened`, `stranded_pushed`, `stranded_held`) with the
   repository, branch, PR and owner.
3. A live pass after the install: the count per class across every driven
   repository, before and after, and how many worktrees and GiB were freed
   as a result.

## Resolution

gist: `relais programme stranded` finishes, before a tick starts a ticket, the work a gone session left: it pushes it, opens its PR, reruns cancelled checks, rebases and lands, merges a green PR that contains its base, hands what needs a session (red, conflicting, unreviewed) to one model run, and holds and pages uncommitted files and `held:` work; it never touches a live owner's work and never deletes anything.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/lemon-cave-the-tick-finishes-stranded-work-before-it-starts.md

Shipped in PR #1387 and released as relais v0.122.0. The decision record is
[ADR-0023](../../../.adr/records/0023-the-tick-finishes-stranded-work.md);
the plan is
[2026-12-24-tick-finishes-stranded-work](../../plans/2026-12-24-tick-finishes-stranded-work.md).

1. **Fixture tests, one per class**:
   `crates/relais/tests/programme_stranded.rs` and the unit tests of
   `greenlift-programme`'s `programme::stranded`. Every class of the
   question is covered (merge, rebase and land, open a PR, report in-base,
   push, hold and page once, leave a live owner).
2. **`events.jsonl`**: each merge, PR, push and hold writes one line before
   it is recorded, `stranded_merged`, `stranded_pr_opened`, `stranded_pushed`
   or `stranded_held`, with `repo`, `branch`, `head`, `pr` and `owner`; a
   rerun of cancelled checks writes none.
3. **Live pass, 2026-12-25**, with relais 0.122.0 and greengate 6.25.2, over
   every driven repository (7514 branches each time):

   | Class | Before | After |
   |---|---|---|
   | unpushed (push) | 20 | 14 |
   | no PR (open one) | 25 | 14 |
   | behind (rebase and land) | 14 | 12 |
   | cancelled checks (rerun) | 5 | 0 |
   | ready (merge) | 0 | 2 |
   | held (12 `held:` lines, 2 uncommitted files) | 14 | 14 |
   | needs a session | 109 | 123 |
   | reported (closed unmerged 32, in base 4) | 36 | 36 |
   | waiting / backing off | 2 / 0 | 10 / 5 |
   | unreadable | 6 | 0 |
   | live owner | 4 | 4 |
   | owner unknown (left alone) | 7279 | 7280 |

   The live pass (`relais programme stranded --yes --json`) exited 1, as a
   pass with a failed step must. It did 35 things: it pushed 1 branch,
   rebased and landed 3 (the 4 `stranded_pushed` lines), opened 12 PRs, reran
   5 cancelled runs, and held 14 branches (14 `stranded_held` lines), each to
   be paged once by branch, head and reason (branch and reason only while its
   ticket is open). Whether the pages were delivered was not checked.

   A pass is bounded per repository: one push or land, five new PRs and one
   merge. The 37 rows over those bounds (13 push, 11 rebase and land, 13
   open) were left for later passes, which is why the "after" counts fall
   slowly.

   Five pushes failed, each refused by `greengate land` at the gate, and each
   used its repository's one push place: duro-app `feat/one-invitation`,
   greenrack `prog/follow-ups/f456-fold`, greenspotter
   `prog/follow-ups/fold-inland-lake`, homelab-preview-operator
   `prog/follow-ups/t114-oidc-secret-name-single-source` and relais
   `docs/file-admission-ticket`. They back off for an hour, and a second
   failure on the same head goes to a session. The recorded error is only the
   gate's banner, not which gate refused. One more push, greenrack
   `prog/follow-ups/f32-pinned-island-in-system-follower-canvas`, was
   refused because a process still ran in its worktree.

   "Needs a session" rose by 14, and no row left that class. The new rows:
   6 `happier` branches that were unreadable before (the Forgejo timeout)
   now read as red checks, 4 PRs this pass opened are conflicting, red or unreviewed,
   and 4 of the 5 it reran are conflicting or unreviewed. The drive takes them within its caps.

   **Merge: proven by fixtures only.** The pass merged nothing, because no
   green PR contained its base before it ran, so no live merge was observed.
   Both merge rows of the "after" run are PRs this pass pushed, decisions
   #925 and sre-agent #171. Both were checked: open, every check green, and
   the head contains `main`. A later pass merges them.

   The 16 PRs and pushes were read back from GitHub and Forgejo at the heads
   the events name. Before the pass, only 2 of the 45 push and open rows were
   checked by hand, not all of them as the plan asked. The read-back
   afterwards covered every PR and push.

   **Known gap, still open.** A GitHub `UNKNOWN` mergeability is read as
   unreadable, and the pass exits 1. It did not occur in these runs: the 6
   unreadable rows before were one Forgejo timeout, and the "after" run
   exited 0. Asking once more after a short wait is left for a follow-up.

   **Worktrees and GiB freed by the pass: 0.** The pass deletes no worktree
   or branch: an in-base branch is reported, and `worktree-sweep` removes it
   once it is released. On the host, 86 linked worktrees and 67 GiB free
   before, 85 and 69 GiB after. That difference comes from other sessions,
   not from the pass. A worktree is freed later, when a PR the pass opened
   or landed merges and is released.
