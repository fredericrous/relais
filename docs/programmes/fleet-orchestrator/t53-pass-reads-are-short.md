+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A drive pass over a map with nothing to do reads little

## Question

Filed from [t52](t52-tick-round-is-short.md)'s Resolution. t52 made a drive over all maps fetch each repository once, but a dry-run round at 62 maps still took 13 min 22 s (debug binary, load about 23), not under 2 minutes. One pass of the `fleet-orchestrator` map takes about 13 s, with about 240 git calls (76 `rev-list`, 75 `log`, 36 `rev-parse`, 8 `merge-tree`); `frontier` is 1.6 s of it and `capacity` 0.03 s. Which pass reads can a map with nothing ready and no ended launch skip (the branch and worktree reads), or can passes run in parallel under their own drive locks with a capacity read safe for it? Either changes pass logic.

## Look at

- `crates/relais/src/cli/programme/drive.rs` and the pass code it calls: which of the 240 git calls a map with nothing ready needs.
- The capacity read, if passes run in parallel.
- [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md): a parallel or time-boxed pass also bounds a hung frontier.

## Answer looks like

A merged change with a test, and a Resolution with the round time on this Mac before and after (release binary, load stated), the time to the first pass line, and the time from "ticket ready" to "launched" for one real ticket. Target: a round under two minutes at 66 maps, or the number reached and why. The drive lock, judgement caps, capacity read and spend ceiling hold as before.

## Resolution

gist: a pass judges only the open, not-held tickets' branches, so a map of closed tickets no longer runs `rev-list` on each; the dry-run round falls from 12 min 52 s to 6 min 0 s and the 2-minute target is not met (t55 files the next cost).

Change: `Programme::branch_heads(gate, only)` in
`crates/greenlift-programme/src/programme/load.rs` takes the ids to judge and
passes them to `ref_heads` as `Some(only)`; `read_parked` in
`crates/relais/src/cli/programme/drive.rs` passes the ids of tickets that are
open with no `held:` Handoff, through one `parkable` predicate that
`parked_heads` shares. The cost was `read_parked` judging every `prog/<slug>/*`
ref (`rev-list`, then `log` or `merge-tree`) and then dropping every head whose
ticket is not open. The frontier already restricted its own judging
(`standings`). Drive lock, judgement caps, capacity read, spend ceiling, reap
and disk floor are untouched. Tests: `ref_heads_judge_only_the_tickets_asked_for`
(real repository: a squash-merged closed branch and an unmerged one; an open
ticket whose branch is merged is still returned with `merged = true`) and
`only_parkable_tickets_have_their_branches_judged` (open kept; held and closed
excluded; the same set `parked_heads` keeps). The tests show the filter, not
that git is skipped: git failures are swallowed by `answered`, and the saving
is shown by the git-call count below.

Measured on this Mac, 2026-12-17, release binaries, `drive ... --dry-run
--no-fetch` with `NO_COLOR=1`, installed relais 0.114.0 for before:

- One pass of `fleet-orchestrator` (git shim on `PATH`, load average about 72):
  244 git calls before (82 `rev-list`, 78 `log`), 99 after (11 `rev-list`, no
  `log`): 59% fewer, not the 75% the plan asked for. 43.4 s before, 19.7 s
  after (wall clock, load 72). Stdout byte-identical.
- `drive --all`, 62 map directories: 772 s before (load about 23 at the end),
  358 s after (load 23 to 64). The time to the first stdout line of the
  after-run was about 126 s: the passes print as they finish, and the reap and
  ordering come first. Output differed only where another session's work
  changed a map between the two runs.
- The time from "ticket ready" to "launched" for one real ticket was not
  measured: no ticket became ready while this ticket ran.

Not met: the round is 6 min, above the 5-minute bar and the 2-minute target.
What remains per pass is about 5.8 s of fixed reads: each pass starts several
`relais` subprocesses (`frontier`, `launches`, `capacity`) and each loads the
map from git (`ls-tree` and a `log --full-history` over `docs/programmes/`, 4
times in a pass), plus the 8 `merge-tree` calls for open branches. The next
cut is [t55](t55-pass-loads-the-map-once.md).
