+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The pass summary names each wait reason

## Question

The pass summary shows only one reason when tickets waited for different ones.
Name each distinct reason (with its count). Low priority.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/cli/programme/drive/queue.rs`.

## Answer looks like

A test with two tickets waiting for different reasons: the summary names
both.

## Handoff

2026-12-29, held: relais did not accept the change, so it is not merged.
The ticket stays open.

- Done: the plan (`docs/plans/2026-12-29-summary-names-each-wait.md`) and its
  Phase 1 code, tests, feature Rule and release note, all on this branch.
- `run-663c43d66bf2f-33c9`, `cancelled`: `plugin-test` failed on
  `closing_the_terminal_ends_the_viewer_within_a_second` (`dainty-foal`); its
  repair changed nothing and reached the wall time.
- `run-663c57ab37720-10160`, its successor on the same candidate, `failed`: 456
  passed, 1 failed,
  `release_scenarios::an_interrupted_worker_is_reconciled_by_resume_without_a_second_worker`.
  It passed alone afterwards on this tree.
- By hand on this tree: the 266 `cli::programme::drive` tests pass, after the
  review's fixes and a rebase on a2bf0791bf, which no relais run has seen. The viewer
  test failed once in one run of its file, then passed 21 times in a row here
  and 21 on the base commit. That does not prove either failure is only flaky.
- `run-663c66dd0db3b-cd48`, `blocked (dirty_base)`: started by mistake after the
  hold was due; it verified nothing.
- Next: verify the committed branch with relais. When accepted, tick the plan's
  phase, close the plan and the ticket, review what changed since, land and merge.
