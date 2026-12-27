+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# A host-slot wait still spends the run's wall clock

## Question

Filed from the held report of follow-ups jaunty-orbit (session
`5460dc81-31ff-46ad-9dc4-aab16af215bf`, 2026-12-26). Its last line:
`HELD relais run run-66382232adb06-d9ca ended budget_exhausted (queued for a host slot)`.
Its leftover: "a relais run can spend its whole budget queueing for a host slot
(run-66380adcb3f7f-9be9 and run-66382232adb06-d9ca). Queue time should not
count against it."

f273 (closed 2026-12-19) already decided that a run's budget is not consumed
while it waits for a host slot, but it changed `total` only: the overrun past
`admission_wait_seconds` extends `total_remaining`. Neither run stopped on
`total`. Both stopped on `wall_clock`, the `work` budget
(`max_wall_seconds = 3600` in `relais.toml`), while still in the host-slot line.
From `~/.local/state/relais/runs/<run>/events.jsonl`:

| run | first event | last event | `waiting_for_slot` events | f273 extensions | at the stop |
| --- | --- | --- | --- | --- | --- |
| run-66380adcb3f7f-9be9 | 03:03:03Z | 04:39:21Z | 66, 03:04:06Z to 04:11:29Z | 18, 136, 322, 354 s | `still queued for host_slot at position 1` (04:39:12Z), then `budget_exhausted` `limit_reached` `{"limit":"wall_clock","suspended_ms":0}` |
| run-66382232adb06-d9ca | 04:47:27Z | 06:27:04Z | 73, 04:48:08Z to 06:03:46Z | 212, 267, 375, 536 s | `still queued for host_slot at position 3` (06:26:37Z), then the same `wall_clock` stop |

Both stderr lines read `the work budget is exhausted (spent by the run); raise
limits.wall_seconds or the repository's max_wall_seconds`. Neither run's full
test suite finished, and the ticket was held on that.

The module says a wait never consumes `work`
(`crates/greenlift-policy/src/policy/budgets.rs`, module doc: "A wait consumes
its own budget and `total`, never `work`"; `charge_wait` adds the wait to
`waited_in_work`). So one of these holds, and the answer says which, measured
on these two runs:

1. A host-slot wait is not taken out of `work` on some path. Candidates: a wait
   that is not charged through `charge_wait` (a verification command's own
   queue, such as greengate's `hostSlots` inside `pre-commit-cargo-test`, which
   relais sees as a running command), the wait in progress at the moment `work`
   is read (charged only at a tick or on drop), or a wait before `work_started`.
2. `work` really was spent (worker turns, repairs, reviews and checks
   reaching 3600 s), and "queued for a host slot" in the stop is where the run
   stood, not what spent it. Then the stop line should say what spent the work,
   and the session's leftover is a misreading.

## Look at

- `crates/greenlift-policy/src/policy/budgets.rs`: `charge_wait`, `awake_worked`, the `work` reading and `exhausted`.
- `crates/greenlift/src/runner/machine.rs` near the `"limit": "wall_clock"` stop.
- `docs/programmes/follow-ups/f273-host-slot-overrun-outside-total.md` (its Resolution) and ADR-0015 rule 2.
- Related, open: `satin-fable-show-the-extended-total-in-the-budget-exhausted.md` (the stop detail names neither figure) and `f222-budget-exhausted-launches-its-own-successor.md`.

## Answer looks like

The split of each run's 3600 s of `work` into worker, verification command and
wait time, read from the run's events and the ledger. If a wait was charged to
`work` (reading 1), the fix and a test: a run whose verification waits in the
host-slot line past its `work` limit does not stop on `wall_clock`. If not
(reading 2), the `wall_clock` stop detail names what spent the work, with a
test.

## Resolution

gist: no host-slot wait was charged to `work`; checks spent it, and the work-budget stop now names what did

Reading 2 of the question. Measured from both held runs' events:

| run | workers | checks | of which `pre-commit-cargo-test` (two tries) | setup, other | excluded waits |
| --- | --- | --- | --- | --- | --- |
| run-66380adcb3f7f-9be9 | 0 s | 3589 s | 3462 s (1802 timed out, 1660 cut) | 11 s | about 2165 s |
| run-66382232adb06-d9ca | 244 s | 3338 s | 3163 s (1803 timed out, 1360 cut) | 18 s | about 2360 s |

`still queued for host_slot` came after: the next command joined the line with
no work left. Charging is unchanged. The `wall_clock` stop detail and the
`limit_reached` evidence now name what spent the work (a package run's parts
read "spent by this package"), and a queue line reached with the budget spent
says the wait was not charged to it.
Plan: `docs/plans/2026-12-27-wall-clock-stop-names-spend.md`.
