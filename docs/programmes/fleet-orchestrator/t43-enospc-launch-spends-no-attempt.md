+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A launch that fails on ENOSPC spends no attempt

## Question

Filed from [t42](t42-tick-cleans-worktrees-and-guards-disk.md)'s Resolution. A launch that fails on a full disk keeps its attempt, the t36 shape: the failure is the environment's, not the ticket's. Should a launch that fails with ENOSPC record an environment cause (`disk_low`, which `run-lessons/cause-counts.py` already classes as infra) and leave the ticket launchable, so that it is relaunched once the disk floor clears instead of being given up after its attempts? A launch that fails for any other reason still spends its attempt.

## Look at

- [t36](t36-rearm-given-up-events.md): how the drive treats a failure that is the environment's.
- `crates/relais/src/programme/launch.rs` and `launch/record.rs`: where a launch records its outcome and spends an attempt.
- `crates/relais/src/programme/disk_floor.rs`: the floor that already refuses launches below 20 GiB; a launch that fails just above it is the case this covers.
- `docs/programmes/run-lessons/cause-counts.py`: the `disk_low` cause.

## Answer looks like

A test in which a launch whose spawn fails with ENOSPC records no spent attempt and the ticket stays launchable, and a test in which the same launch failing for another reason still spends one. The Resolution names the record the launch writes.

## Resolution

gist: an event run that dies of a full disk (ENOSPC) spends no attempt and is retried after a backoff; any other failure still spends one.

The premise needed one correction. A launch whose spawn itself fails never
spent an attempt: `start_run` puts the key back as it was, and a failed ticket
`launch --detach` releases its claim, so the ticket is relaunched on the next
tick. The attempt is spent when a spawned run *dies* of ENOSPC (a result or
stderr that names it). That is now the t36 shape:

- `launch::disk_full` reads `ENOSPC` / `No space left on device` in the run's
  result or stderr file; `drive::run_disk_full` wraps it.
- The cli drive treats such a run like a dead network: free under the same
  `NETWORK_RETRIES_MAX` ceiling, marked `network: true` in `earlier`, held back
  `NETWORK_BACKOFF_SECS`.
- The record it writes: one budget-events line a UTC day,
  `{"kind":"disk_full","cause":"disk_low","source":"drive","programme":…}`.
  `cause: "disk_low"` is the class `run-lessons/cause-counts.py` already calls
  infra. It is not paged: the t42 `disk_low` page belongs to the floor.
- Tests: `a_run_that_dies_of_a_full_disk_keeps_its_attempt_count`,
  `a_disk_full_hold_is_recorded_once_as_disk_low_and_spends_nothing` and
  `a_run_that_fails_for_another_cause_still_spends_its_attempt`
  (`crates/relais/tests/programme_drive.rs`), and
  `a_full_disk_text_is_disk_full_and_nothing_else_is` (`launch.rs`).
- The stderr match is loose on purpose: any `ENOSPC` or `No space left on
  device` in a run's result or stderr counts. The launcher writes no text of
  its own on a full disk (the words come from the OS or the worker), so there
  is nothing narrower to match. A run it misreads stays free only up to
  `NETWORK_RETRIES_MAX`.
