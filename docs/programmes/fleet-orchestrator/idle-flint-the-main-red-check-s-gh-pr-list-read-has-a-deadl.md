+++
type = "task"
mode = "afk"
status = "open"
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
