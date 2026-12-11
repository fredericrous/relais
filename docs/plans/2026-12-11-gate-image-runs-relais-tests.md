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

- relais: none — docs only (a ticket Resolution)
- homelab: none — one apt package in a Dockerfile, reviewed by CI

## Verification

A pod on wk-3 from the rebuilt image runs `cargo test --no-fail-fast` on the
current relais tree: zero failures, wall time below 6m08s. Runs that were
preempted are rerun, not recorded.
