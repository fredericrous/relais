+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a once-only stderr line lost to a closed stderr is said again

## Question

Filed from the leftovers of [shy-walrus](shy-walrus-tick-path-and-stranded-spawn-eprintln-calls-pani.md) (greenlift PR #1891, merged as 89a07c9908); low. A once-only stderr line that a closed stderr swallowed still counts as said, so it is not said again once stderr is open. The backend review raised this and the plan records it as `deliberate`. Decide whether the line should count as said only when its write succeeded; if so, change the once-only helpers on the `programme tick` path to mark a line said after a successful write, with a test.

## Look at

- The once-only say helpers on the tick path in the greenlift crate, and the shy-walrus plan `docs/plans/2027-01-01-tick-survives-closed-stderr.md` where the behaviour is recorded as `deliberate`.

## Answer looks like

Either the once-only lines are marked said only after a write that succeeded (with a closed-stderr test), or the ticket records why the current behaviour stays.
