+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t10-adr-0014-cap-amendment"]
repos = ["relais"]
+++
# Remove the `HeavyLocal` count cap from admission and heavy.rs

## Question

Remove the coordinator's count cap on heavy local work, as t06 decided: with
slots on, greengate's slot queue is the only cap; with `hostSlots 0` there is
no host queue. The `HeavyLocal` request stays, because the disk reservation
and lease liveness ride on it; only its count cap goes. This lands before the
`admission` crate is cut.

## Look at

- `docs/programmes/relais-modularise/t06-slots-off-meaning.md`: the decision
  and the file:line map (`admission/mod.rs:133` and `:1889-1901`;
  `verify/heavy.rs` `Placement::CoordinatorOnly`, `host_share`, the cap check
  near `:1056-1061`).
- `verify/heavy.rs` slot-acquire path: after the change a command waits once,
  in greengate's queue, and a kept slot is no longer handed back.
- Tests for `admissible`, `drain` and `HostSlotsOff`: change the ones that
  assert the cap, keep the disk-hold and lease tests.

## Answer looks like

- About 13 lines gone in `admission/mod.rs` and about 40 in `verify/heavy.rs`
  (count them in the Resolution), `HeavyLocal` out of the capped group.
- A test that two heavy runs with slots on wait in one queue, not two, and one
  that `hostSlots 0` starts both without a relais wait.
- No other class (model, indexing, training, remote) changes behaviour.
- The Resolution says what the person accepted: the unsafe-directory case
  (t12) is still only a warning until t12 lands.

## Resolution

gist: the `HeavyLocal` count cap is gone; heavy runs share the host-slot queue.

Merged in relais#678 (merge 564e94fa). The cap is removed and the
`HeavyLocal` request stays. The host-slots-off heavy test now asserts both runs
start with no wait; the coordinator test kept `HeavyLocal`. The only
`Cargo.lock` change was the greenlift-policy 0.98.0 refresh, which the person
signed off as a verification input. ADR-0021's two history lines were updated
in greengate (greenharness/greengate#587, merge 5933a3d2). The unsafe-directory
case stayed a warning until t12 (relais#679) made it loud.
