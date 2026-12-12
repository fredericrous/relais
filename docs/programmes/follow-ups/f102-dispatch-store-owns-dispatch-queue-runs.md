+++
type = "task"
mode = "hitl"
status = "closed"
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

## Resolution

gist: no `DispatchStore`: `dispatches`, `queue` and `runs` stay in `AdmissionState`, because a store of methods would not make `Dispatch` or `Run` change in one place.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f102-dispatch-store-owns-dispatch-queue-runs.md

Counted on origin/main 8a1b49e57: 110 direct accesses to the three fields in
`admission/*.rs`, 78 outside tests (decision 30, lifecycle 34, reconcile 17,
status 12, native 7, groups 5, training 5, local_gate 4, mod 6; test reads of
`status.runs[..]` are in the counts).

- The children that touch them, `decision` and `lifecycle`, are the state
  machine itself. Most sites are `get_mut` followed by writes to `Dispatch` or
  `Run` fields (`dispatch.state = ..`, `run.reserved_micros += ..`), and several
  mutate two of the three maps in one step (admit: queue, dispatches and run;
  release: dispatches, run and queue). A `DispatchStore` that wraps the
  `BTreeMap`s would only rename `get_mut`; the field writes would stay in the
  children, so a change to `Dispatch` or `Run` still reaches them.
- Making the shapes change in one place needs transition methods
  (`admit`, `settle`, `release`, `expire`), and those are `decision` and
  `lifecycle` moved into the store. That is a rewrite of the two largest
  children, not a seam. t30 and t21 already gave every child its own state
  where it had one; what is left is state the transitions share.
- Taking all three fields in one store would also break the borrows that
  `decision.rs:607-623` uses (`mem::take` of the queue while admitting).

Nothing changes in code, and the test count is untouched. Reopen if
`Dispatch` or `Run` change often enough that the fan-out costs; the first cut
would then be transition methods on `Run` only (reserve, settle, forget), which
has the fewest cross-map sites.
