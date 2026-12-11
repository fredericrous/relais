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
- `ci.yaml`: the suite step runs `tini -s -- cargo test` on Linux (below), and the suite and "skipped" steps read either `pre-push-cargo-test`
  or `pre-push-cargo-test-linux`. A cluster block is `x86_64-linux`, so only
  that leg matches it; macOS and Windows still run.

- The gate command is `tini -s -- cargo test`: Argo's emissary is PID 1 in a
  Workflow pod and leaves orphans as zombies, which failed four process-group
  tests on the first lane run (t35's pod ran tini as PID 1). The scope adds
  greengate.conf and `.github/**/*.yaml`, so a change to the gate runs it.
- `scripts/ci-release-platforms.sh` accepts `pre-push-cargo-test-linux` for
  x86_64-linux only (else the release guard would block once the Linux leg
  skips and so signs nothing), with a test; release.yaml's comment says so.
- `every_worlds_fake_claude_is_the_one_warmed_inode` (the second lane failure)
  asserts a hard link; a pod keeps `TMPDIR` on another volume than `target/`,
  where `install_script` documents a per-world copy. The test now skips its
  assertion when no hard link can be made from the shared fakes into a world.

- `ci.skip-needs-the-same-command`: `tini -s -- cargo test` is the command,
  and CI's Linux leg runs that same command (it installs tini; macOS and
  Windows run plain `cargo test`). A test in `scripts/test_ci_platform.py`
  keeps the conf line and the CI step equal. A later greengate that supplies
  the init itself would let both go back to plain `cargo test`.

## Non-goals

No change to the sign job (it signs `pre-push-cargo-test` per leg).

## Code review

- relais: none (config and workflow only; reviewed by implementation-review)
