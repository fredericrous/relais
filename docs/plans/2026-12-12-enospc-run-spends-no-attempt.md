---
status: approved
branch: prog/fleet-orchestrator/t43-enospc-launch-spends-no-attempt
repos: [relais]
ticket: relais:fleet-orchestrator/t43-enospc-launch-spends-no-attempt
---
# A run that dies of a full disk spends no attempt

## Goal

An event run that fails because the disk is full (ENOSPC) is the
environment's failure, like a dead network (t36). It keeps its attempt,
records the cause `disk_low`, waits out a backoff and is relaunched; any other
failure still spends its attempt.

## Approach

- `launch::disk_full(bytes)`: a result or stderr text naming `ENOSPC` or
  `No space left on device`.
- `drive::run_disk_full`, beside `run_network_down`.
- cli drive: `last_run_network_down` stays, `last_run_disk_full` joins it and
  `last_run_cause` returns `Network` or `Disk`; a disk-full run is free under the same
  `NETWORK_RETRIES_MAX` ceiling and `PastRun.network` marker, backs off
  `NETWORK_BACKOFF_SECS`, and the first one of a UTC day appends one
  `disk_full` line (`cause: "disk_low"`, the class `cause-counts.py` calls
  infra) to the budget events. It is not paged (the t42 `disk_low` page is the
  floor's).
- A spawn that fails with ENOSPC already puts the key back unchanged; its
  warning now names `disk_low`.

## Verification

Integration tests in `tests/programme_drive.rs`: a run dead of ENOSPC keeps
`attempts` and marks the past run free; a run dead of another cause spends
one. `cargo test -p relais programme`.
