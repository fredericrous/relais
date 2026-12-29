+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The main-red check's gh pr list read has a deadline and fails closed

## Question

Filed by the fold of
[sheer-hare](sheer-hare-main-red-git-text-has-a-deadline.md) (PR #1480), from
its session's leftovers. sheer-hare bounded the main-red check's git calls,
but the `gh pr list` look-up of an open repair PR in
`crates/relais/src/cli/programme/ci_gh.rs` still reads a failure as "no open
PR", so a failed `gh` can file a duplicate repair ticket. Its output read can
also wait forever when a child of `gh` keeps the pipe open after `gh` exits.
Make a failed or timed-out look-up an error the pass reports and retries next
pass (as sheer-hare did for git), and bound the output read, not only the
process.

## Look at

- `crates/relais/src/cli/programme/ci_gh.rs`: the `gh pr list` look-up and
  `run_timed`.
- `git_answer` in `crates/greenlift-programme/src/load/git.rs` and the
  pass's gate, which sheer-hare's change uses.
- Follow-up f261 (a typed CI error) for overlap.

## Answer looks like

A merged change with tests: a fake `gh` that fails, and one that exits while a
child holds stdout open; both end within the wall, file no repair and say the
next pass looks again.

## Handoff

## Resolution

gist: a failed, timed-out or unparsable `gh pr list` files no repair and is looked up again next pass, and a held output pipe no longer outlives the child's wall

A `gh pr list` that cannot be read is now an error of the repair look-up
(`RepairLookUpError`): the guard claims no marker, queues nothing, logs one
line with the `gh pr list` command to check, and asks again next pass.
`run_timed` waits for the exit and the output it uses under one wall (stdout on
success, stderr on a failure), so `next-id` and release waits get the same
bound. The typed CI error stays follow-up f261. Plan:
[repair-pr-read-fails-closed](../../plans/2026-12-29-repair-pr-read-fails-closed.md).
