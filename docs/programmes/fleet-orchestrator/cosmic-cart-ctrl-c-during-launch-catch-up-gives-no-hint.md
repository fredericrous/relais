+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Ctrl-C during launch catch-up gives no hint

## Question

From honest-angel (PR #1733), filed by its fold. The first Ctrl-C during a
launch's catch-up gives no hint that it stops only after the current local
step, and a second Ctrl-C leaves the ticket's claim held.

## Look at

- `crates/greenlift-programme/src/programme/launch/catch_up.rs`.
- `crates/greenlift/src/cli/programme/launch.rs`, `catch_up_branches`.
- trim-bird (Ctrl-C on `drive` under a pseudo-terminal) for the drive's existing interrupt handling.

## Answer looks like

The first Ctrl-C prints that the launch stops after the current step, and a
second one releases the claim it took (or the launch never leaves it held),
with a test that fails without the change.

## Handoff

2026-12-31, held: the code is done and reviewed on this branch (the reviews are
in the plan's Implementation review), but relais run-663e38b91f4b6-ec62 ended
`budget_exhausted` in verification, so no run accepted it. Next, in the worktree
`relais-wt-cosmic-cart`: verify the branch (a relais `verify` run, or the checks
the plan's Observed lists as not run), write the Resolution, close the ticket,
land and merge. Nothing needs redesign.

Leftover to file: a launch whose claim release fails still deletes its launch
record (`crates/greenlift/src/cli/programme/launch.rs`, after `last_read`), so
the claim stays with a session that has none. It was so before this change.
