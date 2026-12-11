---
status: active
branch: prog/homelab-offload/t35-gate-image-runs-relais-tests
repos: [relais, homelab]
adrs: []
ticket: relais:homelab-offload/t35-gate-image-runs-relais-tests
---
# Gate image runs relais tests

## Goal

relais's `cargo test --no-fail-fast` passes in a `gate-runner` pod, warm,
in less wall time than CI's Linux leg (6m08s). The image gains the missing
tools (homelab #1621, merged: `procps`), and the pod gets the CPU and memory
that makes it faster. The ticket's Resolution records the pod size and why.

## Non-goals

Not t34 (running the gate through amont) and not the DNS lag or quota
findings of t33.

## Code review

- relais: lang:rust, unix (the pod run found two test and signal bugs in `procs.rs`, fixed here)
- homelab: none — Dockerfile only, checked by CI's image build; its PRs merged earlier

## Verification

A pod on wk-3 from the rebuilt image runs `cargo test --no-fail-fast` on the
current relais tree: zero failures, wall time below 6m08s. Runs that were
preempted are rerun, not recorded.

## Outcome

Verification, observed: in a gate pod (4 CPU, 8Gi, image `gate-runner:main-f0f1560`,
tini as PID 1), `cargo test --no-fail-fast` on this branch's tree, warm: exit 0,
3,786 passed, 0 failed, 297 s against CI's 368 s, with `TMPDIR=/cache/tmp` beside `target/` (without it one test failed). A 2 CPU, 4Gi pod passed in
432 s. The image needed `procps` (homelab #1621) and git 2.47 plus `make`
(#1625); two relais tests killed the pod and are fixed here (a wrapped PID
reached `kill(2)` as a process group; a test signalled the pod's own init).
Details and the pod size are in the ticket's Resolution.
