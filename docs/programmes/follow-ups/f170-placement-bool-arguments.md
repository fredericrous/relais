+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Placement takes away and on_busy_defer as bare bool arguments

## Question

Filed from t40's final answer (PR #1003). `Placement::decide` takes `away` and `Placement::linux_gate_waiting` takes `on_busy_defer` as bare `bool` arguments, so a call site cannot be read without the signature open. Rated low and left as is.

Should they become named types (an enum or a small struct), so that a call reads as the decision it makes?

## Look at

- `Placement::decide` and `Placement::linux_gate_waiting` in `greenlift-ledger` `placement`, and their tests.
- Their call sites (preflight for `away`; no production caller yet for `on_busy_defer`).

## Answer looks like

Typed arguments at the signatures, the call sites updated, and the Resolution naming the types.
