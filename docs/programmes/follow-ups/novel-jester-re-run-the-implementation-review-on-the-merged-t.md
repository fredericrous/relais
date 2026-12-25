+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Re-run the implementation review on the merged tree of PR #1235

## Question

PR #1235 (`f273`, the host-slot overrun extending the total) was merged at head
`1e20eee`, the commit that merged `main` into its branch, to clear a Windows test
failure that `main` had already fixed. The implementation review ran on the
branch before that merge and was not run again on the merged tree, so the
review did not see the tree that landed. Run it on the merged tree and report
its findings.

## Look at

- `git -C <worktree> show b172e1a26 --stat`: the merge commit on `main`, and
  the diff from the reviewed head `ce58588` (the branch before `main` was
  merged in) to it.
- `crates/greenlift-policy/src/policy/budgets.rs` (`total_remaining`,
  `charge_wait`, `overrun`) and `crates/greenlift-verify/src/verify/heavy.rs`
  (the `admission_overrun` decision text).
- `.adr/records/0015-a-moving-host-slot-line-outlives-the-admission-budget.md`:
  the 2026-12-19 amendment.

## Answer looks like

An implementation review of the merged tree, launched with a `<<<TREE>>>` block
for `b172e1a26`, whose findings are either fixed in a PR or filed as tickets
here, with the review's verdict recorded in the PR or the ticket.
