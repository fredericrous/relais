+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# migrate names why a stray ledger is refused

## Question

Filed by the fold of relais-modularise
[deep-prism](../relais-modularise/deep-prism-find-what-writes-greenlift-state-before-the-migr.md) from its leftovers (low).

When the stray greenlift ledger is busy or unreadable, `migrate` refuses with
"move it aside" without naming the cause. Make the refusal name it (busy:
wait and retry; unreadable: the error), as the held-lock refusal does.

## Look at

- `crates/greenlift/src/migrate` (the state-dir set-aside check) and
  `Ledger::rows_beyond_schema` in `greenlift-ledger`.

## Answer looks like

- A test per cause showing the refusal text; `make check` passes.
