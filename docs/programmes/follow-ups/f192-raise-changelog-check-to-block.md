+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: every host that runs the hook has amont 6.3.1 or newer, so the pre-push `changelog` check is now `block`.

Checked 2026-12-23:

- The laptop, the only host found that runs this repository's hook: `greengate 6.24.0` (amont is served by greengate).
- The relais-actor image (homelab `scripts/substrate/relais-actor/Dockerfile`): greengate 6.13.0; it pushes only homelab branches.
- The Coder workspace pod and the relais-primary pod: no amont, so no hook runs there. The release workflow pushes only the homebrew tap.
- The v0.114.0 Release run concluded `success` ([run](https://github.com/fredericrous/relais/actions/runs/49774931722)).

A commit that breaks the rule is now refused: `greengate rehearse --wait` exited 1 on `pre-push-changelog`. A clone that pulls this change has the new `greengate.conf` untrusted until `greengate trust` accepts it; the laptop has.
