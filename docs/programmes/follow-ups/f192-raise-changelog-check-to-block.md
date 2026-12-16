+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-23"
+++
# Raise the relais changelog check to block

## Question

f64 found 0 conflicts and passing `collect` releases. Does every host that pushes to relais run amont 6.3.1 or newer? If so, raise the pre-push `changelog` check in `greengate.conf` from `warn` to `block`; otherwise name the hosts that lag.

## Look at

- `amont --version` on every host that pushes to relais.
- `greengate.conf` lines 101-104.
- The v0.114.0 release workflow run (it was in progress on 2026-12-16).

## Answer looks like

Each host's version, the `block` change in a PR when all are 6.3.1 or newer, and the v0.114.0 run's conclusion.
