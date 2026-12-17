+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `relais programme launch` does not check the worktree budget

## Question

f200 added a per-repository worktree budget that clamps each drive pass
(`programme/worktree_budget.rs`, `cli/programme/drive.rs`). The clamp runs
only inside a pass. `relais programme launch` starts a ticket session
without consulting it, so a held event's relaunch (f210's brief) bypasses
the clamp. A repository already at its budget can still gain a worktree
that way.

Should `launch` consult the same budget, and refuse with a message that
names the repository and the headroom, or should a relaunch wait for the
next pass?

## Look at

- `crates/greenlift-programme/src/programme/worktree_budget.rs`: the budget
  and its `in_flight` count.
- `crates/relais/src/cli/programme.rs`: the `launch` command.
- f200's Resolution, item 1 ("a clamp after `relais programme capacity`").

## Answer looks like

A test starts a held ticket's relaunch in a repository at its budget. The
launch refuses with the budget named, and no worktree is created. Before the
fix, the same test starts the session.
