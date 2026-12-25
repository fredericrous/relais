+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["cool-heron-a-driver-clear-test-times-out-waiting-for-t2-to"]
repos = ["relais"]
+++
# Measure launches against the claim lock at 24 worlds again

## Question

With 24 test setups at a time, 16 of 180 `relais programme launch` calls ended
on the claim lock: `the claim lock … stayed held for 2 s`. cool-heron's session
measured this on 2026-12-25 at 18:18, on a base without genial-kite's fix
(#1407, merged at 18:21), which writes claims without a disk sync and counts
the 2 s only while no claim is written. Do launches still end on the claim lock
at that load on today's main?

## Look at

- genial-kite's Resolution, for the cause it fixed.
- `docs/plans/2026-12-25-launch-waits-for-repository.md` (#1412), its
  Verification table.
- The measurement: 60 temporary repositories, 24 at a time. Each has its own
  `RELAIS_STATE_DIR`, a programme `p` with tickets t1 to t3, and the fake
  launcher `FAKE` of `crates/relais/tests/programme_clear.rs` as
  `RELAIS_LAUNCHER`. In each, claim a ticket and start its launch, for the
  three tickets, without waiting for the launches; count exits other than 0 by
  their last stderr line.

## Answer looks like

- The count of claim-lock timeouts over 180 launches, 24 setups at a time, on a
  main that contains #1407 and #1412.
- None: close with the count. Some: what holds the lock, shown by a
  measurement, and a fix that is not only a longer limit.
