---
status: approved
branch: prog/homelab-offload/t34-cargo-test-cluster-gate
repos: [relais]
adrs: [ADR-0100, ADR-0104]
ticket: relais:homelab-offload/t34-cargo-test-cluster-gate
---
# relais `cargo-test` runs on the cluster, CI's Linux leg skips on it

## Goal

relais declares `cargo test` as a pre-push gate for `x86_64-linux` that rides
greengate's detached lane (greengate 6.15.0, t38) in a 4 CPU, 8Gi pod; the
in-cluster signer signs its pass; CI's `test (ubuntu-latest)` leg skips on
that signature. Proof: one labelled demo PR.

## Approach

- `greengate.conf`: `set executor cluster` and `pre-push cargo-test-linux ...
  platform=x86_64-linux cpu=4 memory=8Gi cargo test`. The id is not
  `cargo-test`: that short name is the pre-commit declaration that
  `amont run --stamp pre-commit-cargo-test` and the verify code name, so a
  second `cargo-test` is refused ("already names a check"). `skip cargo-test`
  stays: it still covers the pre-commit declaration and the built-in pre-push
  gate. This differs from t38's plan (drop the skip, one id).
- `ci.yaml`: the suite and "skipped" steps read either `pre-push-cargo-test`
  or `pre-push-cargo-test-linux`. A cluster block is `x86_64-linux`, so only
  that leg matches it; macOS and Windows still run.

## Non-goals

No change to the sign job (it signs `pre-push-cargo-test` per leg), nor to Rust.

## Code review

- relais: none (config and workflow only; reviewed by implementation-review)
