+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Conformance pins the handoff hold's expiry on a retry

## Question

Filed from the relais inbox (2026-11-25, session f138271b, an-t23 follow-up). Add a handoff expiry case to `conformance::run_all_with_clock`: reserve as me, advance past `HANDOFF_HOLD_SECS` from the first grant but not from my retry, then `other` must still get `Held`. The trait doc says a primary should move the hold end on a retry, and no check holds a client to it.

## Look at

- `crates/relais/src/` conformance `run_all_with_clock` and `HANDOFF_HOLD_SECS`.
- The shared-state trait doc for handoff holds.

## Answer looks like

The case added to the conformance suite and passing on every client it runs against.

## Resolution

gist: no change; the expiry case was built in #608 and retired with handoff reservations in #717.

**No change** (2026-12-10, by the agent). The case this ticket asks for
was built and then retired with the API it checked:

- Built: homelab an-t27 added
  `a_primary_ends_a_reservation_hold_from_its_last_grant` to
  `run_all_with_clock` (relais PR
  [608](https://github.com/fredericrous/relais/pull/608), 2026-11-26),
  one day after this ticket was filed.
- Retired: `refactor(programme): drop handoff reservations` (`53f40ce43`,
  PR [717](https://github.com/fredericrous/relais/pull/717), 2026-12-04)
  removed `SharedState::reserve_handoff` and that case. The trait now
  says the shared side holds no `handoff` (`release_tickets` doc in
  `crates/relais/src/shared_state/mod.rs`), so no primary has a handoff
  hold whose end a retry could move.

The property is still tested, on the node side: the claim file's
`handoff` hold ends `HANDOFF_HOLD_SECS` after its claim
(`programme/claim.rs`, the `held` test). Its lapse on the shared side
for `work` holds stays tested on the fake
(`a_work_hold_renewed_stays_and_one_left_alone_lapses`), as the
conformance module doc says.

No stale claim was left: `docs/shared-state.md` and the `shared_state`
module no longer say that a primary moves a handoff hold's end on a
retry. The CHANGELOG's v0.88.0 entry that described that rule is
history; its v0.103.0 entry records the removal of
`SharedState::reserve_handoff`.
