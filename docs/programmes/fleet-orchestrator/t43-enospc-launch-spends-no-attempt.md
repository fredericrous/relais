+++
type = "task"
mode = "afk"
status = "open"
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
