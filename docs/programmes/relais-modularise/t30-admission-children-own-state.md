+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: four field groups of `AdmissionState` moved into the child that owns them (terminal memory to `lifecycle`, disk meter to `decision`, training starts to `training`, write leases to `write_lease`); 171 tests unchanged, behaviour unchanged.

Plan: `docs/plans/2026-12-12-admission-children-own-state.md`.

- `lifecycle::TerminalMemory` holds `finished`/`stopped` and their eviction queues; only `lifecycle` writes it, and `decision`, `training`, `native` and `mod.rs` ask `is_finished` / `has_stopped`.
- `decision::DiskMeter` holds the disk floor, probe and measurement cache; `volumes_for` and the TTL logic are private to it.
- `training::TrainingStarts` and `write_lease::WriteLeases` (with `WriteLease`) own their maps; `decision` and `lifecycle` call `release_held_by`, `status` calls `holders()`.
- Stays in `mod.rs` because several jobs read it: `Dispatch`, `Run`, `Session`, `Lifecycle`, `Binding`, `queue`, `sessions`, `dispatches`, `runs`, `admitted_by_source`, `agent_lease_ttl`, `group_probe`, the group journal, `spend_journal`, `max_over_admitted`. Moving `queue` and the `Dispatch`/`Run` shapes would need a store type that every child borrows, which is a larger redesign than this ticket (follow-up below).
- Checks: `cargo test -p greenlift-admission` 170 passed, 1 ignored (171, test names identical to origin/main); fmt, clippy `-D warnings`, `check-child-cycles.py` (CYCLES: none), `check-module-cycles.py` pass. `mod.rs` 1313 lines, was 1343.

Follow-up (fog): a `DispatchStore` that owns `dispatches`, `queue` and `runs` behind methods would let `Dispatch` and `Run` change in one place; not charted.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/relais-modularise/t30-admission-children-own-state.md
