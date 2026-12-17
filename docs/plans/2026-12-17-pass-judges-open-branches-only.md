---
status: done
branch: prog/fleet-orchestrator/t53-pass-reads-are-short
repos: [relais]
ticket: relais:fleet-orchestrator/t53-pass-reads-are-short
plan-id: p-01MA1VXXA63Q7VZ5N6TR48YZ68
---
# A pass judges only the open tickets' branches

## Review panel

📍 relais · 1 PR · next: Steps 1 to 5. Panel: backend, rust, architect, po, tui, unix (sonnet).
**Changed by review:** one shared parkable predicate; test pins that closed branches are never judged; measurable call-count bound.
**Verdicts:** round 1 six approve-with-changes or approve; round 2 six approve-with-changes, medium and low carried into implementation: test mechanism (ref at a missing object, plus a control that errors), normalised stdout on a frozen state, 5 min bar and rollback if the ready-to-launched time is not lower, follow-up filed before merge.

## Goal

A ready ticket starts within about two minutes whatever the number of maps
(the map's Destination: no person in the loop, no long timers). t52 made a
round fetch each repository once; a round still takes 13 min because one pass
of the `fleet-orchestrator` map runs about 240 git calls (82 `rev-list`, 78
`log`, 12 `rev-parse`, 4 `merge-tree`), measured with a `git` shim on `PATH`
over `relais programme drive fleet-orchestrator --dry-run`.

The calls come from `Programme::branch_heads` (via `read_parked` in the pass):
it lists every `prog/<slug>/<id>` ref, local and `origin`, and runs
`branch_is_merged` (`rev-list --count`, then `log --first-parent` or
`merge-tree`) on each, then `parked_heads` throws away every head whose ticket
is not open. A map with 70 closed tickets judges 70 merged branches to
discard them. `standings` (the frontier) already restricts the judging to open
tickets through `ref_heads(.., Some(open))`; the pass's own read does not.

## Steps

1. In `crates/greenlift-programme/src/programme/load.rs`, `Programme::branch_heads(gate, only)` takes the ticket ids to judge and
   passes them to `ref_heads` as `Some(only)`; `newest_heads` is unchanged.
2. In `crates/relais/src/cli/programme/drive.rs`, `read_parked` passes the ids of tickets that are open with no `held:`
   Handoff, through one helper next to `parked_heads` that `parked_heads` also
   uses as the guard on the result, so the predicate is written once.
   `branch_heads` takes `&BTreeSet<String>` and has one caller.
3. Tests: `branch_heads` over a real repository with an open ticket's branch
   and a merged closed ticket's branch returns only the open one's head
   (and the merged branch is not listed even though its work is on the
   default branch). The closed ticket's branch is never judged: the test
   makes its tip unjudgeable, so it fails if the filter ran after
   `branch_is_merged`. A second case: an open ticket whose branch is merged is
   still returned with `merged = true`. A third covers the helper: an open
   ticket is included, a `held:` open ticket and a closed one are excluded.
4. The drive lock, the judgement caps, the capacity read, the spend ceiling,
   the reap and the disk floor are untouched. The stranded event of an open
   ticket is read exactly as before.
5. Verification: re-run the `git` shim count on the same dry-run before and
   after; time one pass and one `--all` dry-run round with the release binary,
   load stated. The Resolution records the round time before and after, the
   time to the first pass line, and what remains if two minutes at 66 maps is
   not reached (the rest being per-pass `frontier`, 1.6 s, and the fetch).

## Non-goals

Parallel passes and a time box on a hung frontier call (t51): this ticket
takes the cut that changes no pass ordering. Expected: the round is still above two
minutes (62 passes of `frontier` at 1.6 s is about 100 s, plus the fetch); if
so the follow-up is filed before merge and the Resolution names the next cost
and the number reached.

## Code review

- relais: none — a filter pushed into an existing git listing, one call site

## Verification

- Unit test above, and `cargo test -p greenlift-programme -p relais` for the
  touched modules.
- Piloted: the shim call count of `drive fleet-orchestrator --dry-run` drops
  from 239 by at least 75%, to about open refs times 2 to 3 calls plus the
  fixed calls; the Resolution records the open-ref count and the split by
  subcommand. Its stdout is byte-identical before and after on the same map
  state, and the time from "ticket ready" to "launched" for one real ticket
  and the time to the first pass line are recorded.

## Outcome

Observed before the push (release binaries, 2026-12-17, load 23 to 72):

- Shim count, one `fleet-orchestrator` pass: 244 calls before, 99 after (59% fewer, under the 75% bar). Stdout byte-identical.
- `drive --all --dry-run --no-fetch`, 62 maps: 772 s before, 358 s after. Above the 5-minute bar and the 2-minute target: the follow-up (t55) is filed in this PR; the Resolution names the fixed per-pass reads as the next cost.
- Ticket-ready-to-launched time: not measured, no ticket became ready during the run.
- Step 3 as built: tests call `branch_heads` on a `Programme` (and `ref_heads` for the merged-open case); the unjudgeable-tip setup was dropped because `answered` swallows git failures, so the saving is shown by the call count.

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, 3 findings (test of `branch_heads` added, the unmet bar recorded here and in the PR, a variable renamed).
- implementation-review (opus) delta: approve-with-changes, 3 resolved; 1 low kept `deliberate: wording` (the ticket Resolution's test list omits `branch_heads_list_only_the_given_tickets`, named here). Rollback and the unmet 75% bar go to the person in the PR body.


<!-- panel: repos=relais reviewers=backend,rust,architect,po,tui,unix body-sha=f0ecf8eff1bd -->
