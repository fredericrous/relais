+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

2026-12-24, session 3ad044e7. Held: relais starts no run on this machine.
Both starts of the Phase 1 fix run (contract `eff256dc4344be0e`) ended
`blocked` with no run id. Cause, read from `relais doctor` and the preflight
code, not from the refusal text, which a `claude -p` session does not see:
since 12:02Z `opus`, the escalation tier, resolves to `claude-opus-5-6`,
which has no price entry in this machine's config, so every run is refused
`native_unpriced`. Agents may not edit that file.

- Unblocks it, either one:
  [the price entries](../follow-ups/f296-price-claude-5-6-models.md), a step
  of the person, or
  [the built-in price fallback](../follow-ups/f295-native-runs-use-built-in-prices.md),
  afk, once released and installed. Check: `relais doctor` prints no
  `! pricing` line for `claude-opus-5-6`.
- The earlier blocker, the rearm rerun drive test, is fixed on `main` (#1359)
  and this branch is rebased on it.
- The spec is the plan
  [tick-finishes-stranded-work](../../plans/2026-12-24-tick-finishes-stranded-work.md);
  its panel is done. Phase 1 is on this branch and nothing calls it. Its review
  left nine findings, listed in the plan, none fixed yet.
- Next: start the saved contract again
  (`.relais/tasks/eff256dc4344be0e.json` in the worktree, not tracked; it
  covers findings 1 to 8), record finding 9 in the plan, then Phase 2
  (`probe.rs`, `forge.rs`, `act.rs`).
- Facts for that work: the board's `owner.state` is `live`, `gone`, `cleared`,
  `stale` or `unknown`; an unreadable record is
  `{"state": "unknown", "record": "unreadable"}`. A stored review is
  `implementation-review/by-tree/<repo>/<tree id>.json` with a `verdict` key.
- Phase 3's `drive/` edits go after umber-mirror merges: it reworks those files.
- A Forgejo head with null statuses made `greengate ci wait` exit 1; greengate
  6.25.2 fixes it and 6.25.1 is installed, so upgrade before the live pass.
