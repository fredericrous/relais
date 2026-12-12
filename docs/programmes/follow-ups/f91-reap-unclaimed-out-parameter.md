+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `reap_unclaimed` takes an output parameter; return the reaped ids instead

## Question

Filed from the relais inbox (2026-12-10, session 39bc7ceb), from t21's implementation review.
`admission/reconcile.rs` `reap_unclaimed` takes `report: &mut ReconcileReport`, an output
parameter. It is pre-existing and was moved unchanged by the t21 split, which kept the change
out of a file split. Should it return the reaped ids instead (`functions.no-hidden-side-effects`)?

## Look at

- `crates/greenlift-admission/src/admission/reconcile.rs`, `reap_unclaimed` and its callers.
- `docs/plans/2026-12-10-split-admission-mod.md`, Implementation review: "reap_unclaimed out-param deferred (follow-up)".

## Answer looks like

`reap_unclaimed` returns the reaped ids, its caller folds them into `ReconcileReport`, and no
test changes its outcome. Or a Resolution says why the output parameter stays.

## Resolution

gist: `reap_unclaimed` returns the reaped ids and `reconcile` builds `ReconcileReport.unclaimed_reaped` from them; no test changed.

The output parameter is gone (`functions.no-hidden-side-effects`); behaviour is
unchanged and `cargo test -p greenlift-admission` passes.
