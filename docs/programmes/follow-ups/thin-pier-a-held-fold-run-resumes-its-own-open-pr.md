+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a held fold run resumes its own open PR

## Question

A `done` event run that ends with `HELD wait: PR <n> … pending` is run again by
a later tick. The new run did not finish the PR the last one left open: it
folded the closure again, on a new branch, in a new PR.

Seen on 2026-12-28 for fluffy-meadow (homelab, agents-many-nodes). Three runs
opened three PRs for one closure, and all three were still open at 04:31:

| run | PR | branch | answer |
|---|---|---|---|
| 9c70a14f | #2620 | `prog/agents-many-nodes/fold-fluffy-meadow` | HELD wait, one check pending |
| e1f65872 | #2624 | `docs/fold-fluffy-meadow-closure` | HELD wait, checks pending |
| 9555eb99 | #2627 | `docs/programme-fold-fluffy-meadow` | HELD wait, 39 of 44 pending |

Each PR adds about 46 checks to a runner pool capped at 3, which makes the next
run time out on pending checks too. The third run named both earlier branches
as superseded attempts and still opened its own PR.

What makes a run after a `HELD wait` that names an open PR take up that PR:
the brief, a fixed branch name for each fold, or no model run at all while the
only thing left is to merge on green?

## Look at

- `crates/greenlift/src/cli/programme/drive/runs.rs` and `pass.rs`
  (`next_attempt`): the earlier runs are recorded on the entry. Check whether
  their answers reach the brief of the next run.
- `crates/greenlift/src/cli/programme/drive/events.rs`, where a `HELD wait`
  answer is retried.
- The three runs' answers, under
  `~/.local/state/relais/drive/1842bd607c38-agents-many-nodes/runs/`.
- steep-quail in fleet-orchestrator (an ended session is folded once by either
  tick): two ticks, not two runs of one event.

## Answer looks like

A merged PR with a test in which a fold run answers `HELD wait` with an open PR,
and the next run of that event works on the same PR and opens no other. A PR
that was closed or merged meanwhile is covered too.

## Resolution
