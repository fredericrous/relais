+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# migrate revert prints one refusal for a held stray lock

## Question

Filed by the fold of relais-modularise
[deep-prism](../relais-modularise/deep-prism-find-what-writes-greenlift-state-before-the-migr.md) from its leftovers (low).

On a `migrate --revert` that stopped after moving the state back, with a
drive lock held in the stray greenlift directory, two conflicting refusals
are printed: wait (the lock is held), and move it aside. Print only the
one that applies (wait, naming the retry command).

## Look at

- `crates/greenlift/src/migrate` (revert hints, the held-lock refusal).

## Answer looks like

- A test for that state shows one refusal; `make check` passes.
