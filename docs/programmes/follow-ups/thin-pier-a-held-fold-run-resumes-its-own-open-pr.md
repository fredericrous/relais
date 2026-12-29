+++
type = "task"
mode = "afk"
status = "closed"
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

gist: every fold of a ticket uses the branch `prog/<slug>/<id>-<session8>-fold`, and a rerun gets the earlier runs' answers, so it finishes the open PR.

The cause: each rerun got the same brief as the first run, with no branch name
and nothing the earlier run answered (`drive/runs.rs`, `start_run`).

Chosen (decided-by: agent (ADR-0080)): both the fixed branch and the earlier
answer in the brief. The branch survives a lost answer; the answers cover pull
requests opened on other branch names. A model-free merge on green was not
taken: it needs a forge client for GitHub and Forgejo in the drive. The `done`
brief covers an open, a merged, a closed and an unreadable pull request, and
takes up the worktree that has the branch.

Tests (`crates/greenlift/tests/programme_drive.rs`): a fold run answering
`HELD wait: PR 7 pending` is followed by a run sent to the same branch with that
answer; a failed run between them does not hide it. The model is a stub, so the
tests check what the run is told, not what a model then does.

Plan: `docs/plans/2026-12-29-held-fold-resumes-pr.md`.
