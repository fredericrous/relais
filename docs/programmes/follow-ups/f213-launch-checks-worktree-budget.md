+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["f210-event-run-cannot-relaunch"]
repos = ["relais"]
+++
# `relais programme launch` does not check the worktree budget

## Question

f200 added a per-repository worktree budget that clamps each drive pass
(`programme/worktree_budget.rs`, `cli/programme/drive.rs`). The clamp runs
only inside a pass. `relais programme launch` starts a ticket session
without consulting it, so a launch run outside a pass bypasses the clamp. A
repository already at its budget can still gain a worktree that way.

Should `launch` consult the same budget, and refuse with a message that
names the repository and the headroom? f210 decides how an event run
relaunches a ticket; if the next pass does the claim and launch instead,
that relaunch is clamped by the pass, and this ticket narrows to a launch run
started by hand.

## Look at

- `crates/greenlift-programme/src/programme/worktree_budget.rs`: the budget
  and its `in_flight` count.
- `crates/relais/src/cli/programme/launch.rs`: the `launch` command.
- f200's Resolution, item 1 ("a clamp after `relais programme capacity`").

## Answer looks like

A test starts a launch in a repository at its budget. The launch refuses with
the budget named, and no worktree is created. Before the fix, the same test
starts the session.
