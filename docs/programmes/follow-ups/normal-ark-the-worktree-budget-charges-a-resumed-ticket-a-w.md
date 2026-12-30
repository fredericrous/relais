+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the worktree budget charges a resumed ticket a whole new footprint

## Question

The worktree budget (`crates/greenlift-programme/src/programme/worktree_budget.rs`)
charges a resumed ticket a whole new footprint, though its worktree is already
on disk. On 2026-12-27 this kept wooden-sled (`95979882`) out: at 04:11Z two
other tickets started while the budget allowed 0 more. Should a resumed ticket
be charged only what its worktree does not already hold?

## Look at

- `crates/greenlift-programme/src/programme/worktree_budget.rs`: `Budget::of`
  and `allowed`.
- `docs/programmes/follow-ups/svelte-dingo-a-ticket-whose-session-ended-without-merging-is.md`,
  Resolution point 4, which names this gap.

## Answer looks like

A resumed ticket with an existing worktree is charged the difference, or
nothing, and a test shows a resume starts while the budget allows 0 new
worktrees.
