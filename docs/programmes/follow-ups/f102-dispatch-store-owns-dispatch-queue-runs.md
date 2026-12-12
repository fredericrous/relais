+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Put `dispatches`, `queue` and `runs` behind one store type in admission

## Question

Filed from t30's Resolution (PR #905). After t30, `AdmissionState` still holds `dispatches`,
`queue` and `runs` in `admission/mod.rs`, and `Dispatch`, `Run` and `Session` are read by
several child modules. A change to `Dispatch` or `Run` therefore still reaches most children.
Should a `DispatchStore` own those three, with methods that the children call, so the shapes
change in one place?

## Look at

- `crates/greenlift-admission/src/admission/mod.rs`: the struct, and the fields t30 left in it.
- `docs/programmes/relais-modularise/t30-admission-children-own-state.md`, Resolution.
- `docs/programmes/relais-modularise/t21-split-admission-mod.md`, Resolution, "What each split hides".

## Answer looks like

Either a `DispatchStore` in `mod.rs` or a child module, with `Dispatch` and `Run` changing only
there, checked by the child graph and by an unchanged test count (171). Or a Resolution that says
why the shared fields stay in `mod.rs`.
