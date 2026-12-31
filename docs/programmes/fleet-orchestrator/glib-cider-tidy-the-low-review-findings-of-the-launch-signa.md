+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# tidy the low review findings of the launch signal deferral

## Question


Filed from the leftovers of [cosmic-cart](cosmic-cart-ctrl-c-during-launch-catch-up-gives-no-hint.md) (greenlift PR #1784): low review findings left unfixed (reasons in the plan `docs/plans/2026-12-31-ctrl-c-during-launch-catch-up.md`, Decision log).

## Look at

- `Deferral::start` leaves the signal handlers installed if its watcher thread cannot start.
- `Deferral::started` does not end the watcher itself.
- `STOPPING` and `REPEAT` are public in the library crate.
- The `Launching` test helper does not kill its child when an assertion fails.
- The second hint line does not mention the 60 s limit.

## Answer looks like

Each finding is fixed or kept with a stated reason, and the launch tests still pass.
