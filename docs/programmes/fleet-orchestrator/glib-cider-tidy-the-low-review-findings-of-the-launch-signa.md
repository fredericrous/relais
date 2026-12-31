+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: two findings fixed, three kept with reasons (plan `docs/plans/2026-12-31-tidy-launch-signal-deferral.md`).

- Fixed: `Deferral::start` restores the signal handlers when its watcher thread cannot start.
- Fixed: `Deferral::started` ends the watcher itself before restoring the handlers.
- Fixed: the `Launching` test helper kills and reaps a still-running child on drop.
- Kept: `STOPPING` and `REPEAT` stay public, since the `greenlift` crate reads them from `greenlift-programme`.
- Kept: the hint does not name the 60 s limit, to stay within 80 columns.
