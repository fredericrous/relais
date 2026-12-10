+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/greenlift-admission/src/admission/mod.rs` along its jobs

## Question

`crates/greenlift-admission/src/admission/mod.rs` holds 2738 non-blank production lines (`production_lines` in
`scripts/check-module-cycles.py`, measured 2026-12-10), against the
Destination's ceiling of 700. t01 counted its jobs: types and wire outcomes 1159, state setup 323, admission decision 605, lifecycle 423, write leases and reconcile 270, group bindings 270, status 249, the `Gate` trait 284, `LocalGate` 282 (t01's counts, taken before the crate cut).

Split it into child modules, one per job or per group of jobs, so that no
file the split leaves is over 700 non-blank production lines. Each split
must hide something its callers no longer need to know (ADR-0089: a split
that only moves lines to clear the mark is not an answer). Behaviour does not
change. The split may change a crate's internal paths but not its public
items, unless a caller outside the crate already reaches them through a
re-export kept at the old path.

## Look at

- t01's section "Large files, non-test lines per job" (`t01-coupling-map.md`).
- `crates/greenlift-admission/src/admission/mod.rs` and its inline `#[cfg(test)] mod tests`; the tests move with the
  code they test.
- The `holds-until:` waivers in it (`grep -n holds-until crates/greenlift-admission/src/admission/mod.rs`): remove
  the ones the split answers.
- `code.size-signals` (decisions ADR-0089), through `greentopo resolve`.

## Answer looks like

- No production file the split creates or keeps is over 700 non-blank
  production lines. Any that is says why, with a `holds-until:` waiver.
- `cargo check --all-targets`, `cargo fmt --check` and
  `python3 scripts/check-module-cycles.py` pass, and the crate's test count
  is unchanged before and after the split.
- The Resolution lists the new modules with their line counts, and the
  waivers removed.

## Resolution

gist: `admission/mod.rs` split into ten private child modules, one per job; `mod.rs` is now 455 production lines (was 2738) and no file it became is over 465; no public path changed.

Plan: `docs/plans/2026-12-10-split-admission-mod.md`. Each child is a
private `mod`, re-exported by name from `mod.rs`, so every
`greenlift_admission::admission::<Name>` path still resolves and no caller
outside the crate changed (`git diff origin/main --stat -- crates
':!crates/greenlift-admission'` is empty).

Non-blank production lines (`production_lines` of
`scripts/check-module-cycles.py`), after the split:

| file | lines | job |
|---|---|---|
| `mod.rs` | 455 (was 2738) | constants, `AdmissionState` and its private internals, construction, seat and orphan accessors, the group journal, and the binding helpers several jobs share (`CapGroup::of`, `lease_is_stale`, `bind_lease_only`) |
| `decision.rs` | 465 | request, hard limits, disk holds, the queue and its drain |
| `lifecycle.rs` | 395 | bind, heartbeat, wait and resume, release, settle, withdraw, cancel |
| `local_gate.rs` | 281 | `LocalGate` |
| `status.rs` | 270 | snapshot types, `status`, the enforcement line, read-only queries |
| `wire.rs` | 245 | request, decision and outcome types |
| `gate.rs` | 207 | the `Gate` trait and `GateError` |
| `groups.rs` | 174 | process-group bindings and their reconcile |
| `reconcile.rs` | 180 | liveness reconcile, escalation ladder, reaping, adopt |
| `training.rs` | 117 | the Training lease |
| `write_lease.rs` | 44 | one writer per worktree |
| `native.rs` | 652 (unchanged) | |
| `orphan.rs` | 258 (unchanged) | |

**Waivers removed:** none. The file carried no `holds-until:` waiver.

**What each split hides (ADR-0089).** Private to their file, reached by no
sibling: `wire` `one_token`, `takes_one_token`; `decision` the disk probe
cache and reservation arithmetic (`volumes_for`, `disk_hold`,
`reserved_on`, `waiting`), `effective_depth`, `outstanding_reservations`,
`dispatch_bound_to_agent`, `min_opt`, `min_opt_i64`; `training`
`training_holder`, `release_dead_training_holders`,
`live_agents_outside`; `lifecycle` `mark_cancelled`,
`hand_over_terminate`, `remember_stopped`, `forget_settled`,
`remember_terminal`, `descendants`; `reconcile` `reap_unclaimed`,
`escalate`, `reap_runs`; `local_gate` `apply_orphan_effects`,
`sweep_and_apply_orphan_effects` and the state lock (`admission`; the
`native` tests reach it through a `cfg(test)` accessor). `wire` imports
nothing from `admission`: the vocabulary does not know the scheduler's
cap groups (`CapGroup::of` lives in `mod.rs`). The state internals (`Dispatch`, `Run`,
`Session`, `Lifecycle`, `Binding`, ...) stay private to `admission`, and
are shared by the children on purpose: the split hides functions, not
data, so a change to `Dispatch` or `Run` still reaches most children
(follow-up filed: give each job its own state, the queue and reservations
to `decision`, the settled and terminal memory to `lifecycle`).

**Cross-child method calls.** `check-child-cycles.py` sees `use` edges
only, not `self.method()` calls, so the calls were scanned from each
child's production code (`self.`/`Self::` calls to a method another file
defines): decision → mod; status → decision, mod, wire; lifecycle →
decision, mod, native; reconcile → decision, lifecycle, mod; training →
decision, lifecycle, mod; groups → lifecycle, reconcile, mod; local_gate →
status; native → mod; mod → decision, native. Leaving out the `mod.rs`
facade, they order wire < decision < lifecycle < {reconcile, training} <
groups, status < local_gate, with native below lifecycle: no cycle. The
first scan found three (decision ↔ status over `depth_of`, lifecycle ↔
groups over the group journal, native ↔ lifecycle over
`bind_lease_only`); `depth_of` moved to `decision`, and the group journal,
`lease_is_stale` and `bind_lease_only` to `mod.rs`.
Two edges through the facade remain and are accepted: `mod.rs` calls
`decision`'s `discard_unclaimed` (from `unclaim` and `revoke_grant`) and
`native`'s `native_agent_of` (from `report_orphan`), while both call back
into `mod.rs`. `mod.rs` owns the state every child is a method of, so
these are calls within one type, not between two modules' data.

**Checks.** `check-child-cycles.py` on `admission/`: `CYCLES: none`
(a temporary `wire` → `status` import made it exit 1); it now runs in
`make lint` and CI. The `greengate.conf` gate line is not added here:
changing that file needs a `greengate trust` by the person (follow-up
filed).
`check-module-cycles.py`, `cargo fmt --all --check` and `cargo clippy
--workspace --all-targets -D warnings` pass. Tests: 171 on origin/main
and on the branch, the sorted leaf names identical; `cargo test -p
greenlift-admission` 170 passed, 1 ignored, as before. Tests moved with
their code into each child's trailing `mod tests`; the scheduler scenarios
that drive request, lifecycle and reconcile together stay in `mod.rs`,
whose shared helpers are `pub(super)`. `docs/SPEC.md` names the moved
wire test at its new path.
