+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# migrate holds drive locks across the set-aside rename

## Question

Filed by the fold of relais-modularise
[deep-prism](../relais-modularise/deep-prism-find-what-writes-greenlift-state-before-the-migr.md) from its leftovers (low).

`migrate`'s set-aside check takes each drive lock to see that it is unheld,
then releases the locks before it renames the directory, so a drive run can
take a lock in between. Hold the locks across the rename to narrow the race.

## Look at

- `crates/greenlift/src/migrate` (set-aside), `drive::lock_path`.

## Answer looks like

- The locks are held until the rename returns; a test covers a lock taken
  during the check; `make check` passes.
