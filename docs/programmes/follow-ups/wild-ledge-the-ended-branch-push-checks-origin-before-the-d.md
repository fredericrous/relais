+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The ended branch push checks origin before the detached land ends

## Question

Filed from fleet-orchestrator lemon-cave's held report (2026-12-24).

When a ticket session ends with unpushed commits, the drive pushes its branch
(f208). `land` in `crates/greenlift-programme/src/programme/reap/push.rs` runs
`greengate land --detach --json`, and on exit 0 reads `git ls-remote origin`
at once. greengate's AGENTS.md says the detached form "exits at once" and
prints a `greengate land --wait <receipt>` command, which follows the land and
exits with its code. So the read can come before the push, and the drive then
records `push_failed` ("greengate land exited 0 but origin does not hold the
head"), says the ticket is held, and writes the one-hour marker for a push that
is still running and may succeed.

Found by reading both sides, not reproduced: on 2026-12-24 the orchestrator's
`events.jsonl` on this host held no `pushed` and no `push_failed` event. f208's
Resolution says the detached form was never run there, and the tests' fake
gates push before they return, so they cannot show this.

Should the drive follow the receipt within the 5 minute wall, or leave the land
running and settle it on a later pass? A gate suite can outlast the wall.

## Look at

- `push.rs`: `land`, `push_ended`, `RETRY_SECS`, `WALL`; `push_ended_with` in
  `crates/relais/src/cli/programme/drive/steps.rs`.
- The JSON that `greengate land --detach --json` prints, and the exit codes of
  `greengate land --wait <receipt>`.
- lemon-cave's plan also pushes branches with greengate: share one answer.

## Answer looks like

- A test whose fake gate returns before its push lands: no `push_failed` event
  and no marker while the land runs, and `pushed` once origin holds the head.
- A land that is refused after the detach still gives `push_failed` with the
  gate's reason.
- One real detached land of an ended session's branch, its events quoted.
