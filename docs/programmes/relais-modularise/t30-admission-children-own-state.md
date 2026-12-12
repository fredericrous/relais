+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Give each admission child its own state instead of sharing `AdmissionState`

## Question

t21 hid functions behind private child modules, but the children still share the internals of
`AdmissionState` (`Dispatch`, `Run`, `Session`, `Lifecycle`, `Binding`, ...) on purpose. The
architect review of t21 found that a change to `Dispatch` or `Run` still reaches most children,
so the split hides functions, not data (ADR-0089). Should each job own its state: the queue and
reservations in `decision`, the settled and terminal memory in `lifecycle`?

## Look at

- `crates/greenlift-admission/src/admission/mod.rs`: the struct and its private internals.
- The child files `decision.rs`, `lifecycle.rs`, `reconcile.rs`, `status.rs`, `groups.rs`.
- `docs/programmes/relais-modularise/t21-split-admission-mod.md`, Resolution, "What each split hides".
- `ADR-0089` through `greentopo resolve code.size-signals`.

## Answer looks like

Each child owns the state its job reads and writes, and `mod.rs` holds only what several jobs
share. A change to `Dispatch` or `Run` touches only the child that owns it, checked by the child
graph and by a test count unchanged before and after (171). Behaviour does not change.
