+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Drive tests depend on the host's free disk through the floor

## Question

Filed from [t43](../fleet-orchestrator/t43-enospc-launch-spends-no-attempt.md)'s Resolution. The drive tests run under the disk floor (`RELAIS_DISK_FLOOR_GIB`, default 20). This machine has about 10 GiB free, so every drive test idled before the harness pinned `RELAIS_DISK_FLOOR_GIB=1` (`crates/relais/tests/programme_drive.rs`, around line 183). The suite now passes here only because of that pin, and on any host below the floor it would idle the same way. Should the floor be passed into the drive as a value (as the other seams are), so that the tests never read the host's disk and the env pin can go?

## Look at

- `crates/relais/src/programme/disk_floor.rs`: where the floor is read and compared.
- `crates/relais/tests/programme_drive.rs`: the env pin.
- [f99](f99-free-disk-for-workspace-tests.md): the workspace test build's own disk use, a different cause.

## Answer looks like

A decision: the floor is a parameter of the drive, with the env read only at the CLI root, and the drive tests no longer set `RELAIS_DISK_FLOOR_GIB`; the tests pass on a host below 20 GiB free. Or the env pin stays and the Resolution says why an injected floor is not worth it.
