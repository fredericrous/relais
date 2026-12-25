---
id: ADR-0015
status: accepted
decisions:
  - key: execution.resource-budgets
    choice: a run spends time through four explicit budgets, each with its own named end - `work_seconds` (attempts, candidate verification and review after the baseline; the repository's `max_wall_seconds`, narrowed by `limits.wall_seconds`; `budget_exhausted (wall_clock)`), `admission_wait_seconds` (cumulative time queued for a lease, baseline included; machine setting, default 1800; `blocked (admission_wait_exhausted)`; a host-slot wait whose line is still moving outlives it, the time past it extends the total instead of using it (amended 2026-12-19), and it ends blocked after `admission_wait_seconds`, at least 300 s, with no admission and no change of place (amended 2026-11-28)), `disk_wait_seconds` (cumulative time waiting for the disk floor; machine setting, default 600; `blocked (disk_low)`) and `total_seconds` (end to end from the start of the run; `limits.total_seconds`, default the baseline's command timeouts plus work plus both waits; `budget_exhausted (total)`); a wait consumes its own budget and the total, never work; `work` and both wait budgets are charged on the awake clock (a host suspend consumes `total` only, amended 2026-12-15); every command starts with the smaller of its own timeout and what is left of each budget that applies to it, except that a repair or an escalation attempt starts with at least its floor (`[execution] min_repair_seconds`, default 600, and `min_escalation_seconds`, default 900, each capped at the effective `max_wall_seconds`, 0 turning it off) - the work budget is extended by the shortfall when the total covers it and the extension is recorded as `work_extended_s` on `worker_dispatched`, else the attempt is not launched and the run ends `budget_exhausted` with `limit - total` and `cause - repair_floor_exceeds_total`; resource exhaustion is evidence for a decision, never a repair and never a red base; the defaults are a disk floor of 8 GiB, a disk wait of 600 s, an admission wait of 1800 s and heavy slots of cores/4 (at least 1)
    replaces: [ADR-0014]
    reason: relais's host-slot wait ended a run at its admission budget even while the line moved (21 relais waits deferred and 38 hook timeouts in the journal from 2026-11-21 18:00, 14 of the timeouts in a moving line); ADR-0022 in amont makes a wait end on a stalled line instead, and relais follows it for its host-slot wait, where it takes the slots through the same crate
---
# 0015 — a moving host-slot line outlives the admission budget

## Context

ADR-0014 gave `admission_wait_seconds` as the cumulative time a command is queued, and a run ends `blocked (admission_wait_exhausted)` when it is spent. relais's heavy commands queue for host slots through the `greenharness-slots` crate, and amont's ADR-0022 changed what ends a wait there: a line that has stopped moving, not the clock alone. A relais run whose slot line was still advancing was blocked all the same, after a grant was already near.

## Decision

1. **The host-slot wait is bounded by stall.** `take()` keeps the crate's `Stall` rule, with a window of its own (amended 2026-11-28: it was the crate's 300 s). A wait ends after `admission_wait_seconds` (at least 300 s; 1800 s by default) with no admission and no change of place, at any point of the budget, as ADR-0022 decides for every caller of the crate; and while the line moves the wait goes on after `admission_wait_seconds` is spent. `GREENHARNESS_SLOT_STALL_S` (whole seconds from 1) still overrides the window as given, with no floor: it is the test seam and a pilot's knob. A wait with no run around it keeps the crate's 300 s. In the first form of this record (300 s), a single long holder with no admission for 300 s blocked a run sooner than the 1800 s budget did; the amendment removes that.
2. **The overrun extends the total** (amended 2026-12-19: it was charged to the total). Time past the budget is charged to `admission_overrun`, never to `admission_waited`, so `exhausted()` does not end the run after the grant; `total_remaining` allows `total_seconds + admission_overrun`. The stall rule alone bounds a moving line.
3. **A stall ends the wait as the spent budget did.** A `deferred` row, then `blocked (admission_wait_exhausted)`, with the reason `the host slot line made no progress for <window> s at position N` (`<window>` is 1800 by default, amended 2026-11-28); the journal row carries `"end":"stalled"`.
4. **The coordinator's model-work queue keeps its exhaustion.** It charges the same budget and does not take the rule; whether it should is amont's t16.
5. **The disk wait is unchanged.**
6. **A line that cannot be read ends the wait too.** Once the queue is joined, three lock failures in a row end the wait: a `deferred` row with `"end":"io_error"`, a run blocked `admission_wait_exhausted` whose detail and `admission_queue_unreadable` event say the line could not be read. Before the queue is joined a lock error still turns the host slots off, as before. When the third failure in a row is `NotFound` (the line's directory is gone), the wait joins the line again instead, at most 5 times per wait (amended 2026-12-25, see below).
7. **The overrun is said.** A grant after an overrun emits an `admission_overrun` decision with the seconds.

## Consequences

- A run can now spend more than `admission_wait_seconds` queued, with no bound but the stall rule (amended 2026-12-19: it was "up to the total"). While a line moves the total is no longer a hard wall-clock cap; SIGTERM or cancel is the external bound.
- `admission_overrun` is in memory only: no ledger migration, and an older binary reads the same rows.
- Roll back by pinning `greenharness-slots = "4.13"` and removing, in one patch, the overrun, the stall check and the unreadable-line end (they use `Stall`, `WaitEnd` and `POLL_FAILURES` from 5.x).

## Amendment 2026-11-28: the stall window is the admission budget

Amont programme `host-slot-admission`, tickets t32 (decision) and t33 (this change); plan `docs/plans/2026-11-28-relais-stall-at-admission-budget.md`.

Between 2026-11-21 and 2026-11-28, 30 relais runs ended `blocked (admission_wait_exhausted)` on the 300 s stall, 20 of them at the head of the line. The journal that still existed (12 `deferred` or `stalled` rows) showed the next admission by anyone 53 to 2642 s later (median about 513 s; 8 of 12 under 10 min): a full line behind long holders, not a wedged one. Each such run cost a `kind: verify` rerun at the back of the line. So the default window becomes `max(admission_wait_seconds, 300 s)`, 1800 s on a default machine, which is the old coordinator budget and keeps 10 of those 12 runs waiting (600 s would keep 8). It is not `None` (what `greengate slot run` got in amont's t21): relais has a second budget, `total_seconds`, in hours, and a wedged line must still end a run.

- The override keeps no floor and a bad value falls back to the budget default, said once per process.
- Rollback: set `GREENHARNESS_SLOT_STALL_S=300`, or revert the change; neither writes data.
- Check after the release is installed: over one workday of the ledger, no run blocked `host slot line made no progress` at position 0 with another job admitted within the next 10 minutes.

## Amendment 2026-12-15: work and the wait budgets are charged on the awake clock

`work` and both wait budgets are charged on the awake clock: a host suspend consumes `total` only, and `total` stays on wall time as the end-to-end cap. The work account subtracts the sleep inside the work window (outside charged waits and base runs); `charge_wait` charges a wait's own budget with the wait less the sleep inside it, while the whole wait stays out of `work`. The reasons are two counts: 4 of 72 `wall_clock` stops since 11-16 held a sleep that left their work intact, and 4 of 67 wait-budget blocks held a sleep inside their last wait. ADR-0006 §1's v0.76.0 rule (a `work` stop with a minute or more of suspend settles errored) stays as written.

## Amendment 2026-12-19: the overrun extends the total

Decided by the person on 2026-12-19; ticket f273 of the follow-ups programme. Run `run-662fa5f6cfdf4-1831c` queued behind about 13 runs during verification and ended `budget_exhausted (total)` while `cargo test` was still compiling, with no failure; the person reports it happens often. The overrun (host-slot wait past `admission_wait_seconds` while the line moves) no longer uses the total: `total_remaining` is `total_seconds + admission_overrun - elapsed`. The first `admission_wait_seconds` of a wait still spend the total (the default total budgets both wait budgets), as do disk and coordinator waits and host sleep inside a wait; only the seconds past it are returned. A zero `admission_wait_seconds` accrues no overrun. No cap on the overrun is added: a moving line is bounded by the stall rule (rule 1) alone. `work` is unchanged. The `admission_overrun` decision now says the total was extended. A follow-up may add an overrun cap if a line is seen to move for hours.

## Amendment 2026-12-25: a vanished line is joined again

Ticket t45 of the `host-slot-admission` programme; plan `docs/plans/2026-12-19-relais-rejoins-a-vanished-slot-line.md`. A cleaner or a sweep that removed the slot directory under a waiting run ended that run `blocked (admission_wait_exhausted)` as an unreadable line, though the run did nothing wrong. Now, when the third failure in a row after joining is `NotFound`, a new waiter is made, which makes the directory. The wait goes on with the same budgets, and the stall window starts again at each rejoin. It emits an `admission_queue_rejoined` decision each time. The place in line is lost either way, since the tickets went with the directory. The rejoins are bounded at 5 per wait. When the line cannot be made again, an `admission_queue_rejoin_failed` decision is emitted and the wait ends as rule 6 says. Any other lock failure still ends the wait after three in a row. Holders that survive the removal keep their locks on the unlinked files, so a rejoined waiter can be admitted beside them. That is accepted, because the alternative was ending the run.
