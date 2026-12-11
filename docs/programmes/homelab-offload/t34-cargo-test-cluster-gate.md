+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t32-cluster-signer-platform-bound-gates", "t33-rust-cache-measured-build", "t35-gate-image-runs-relais-tests", "t38-greengate-places-linux-gates", "t39-land-publishes-cluster-block"]
repos = ["greengate", "homelab", "relais"]
+++
# relais `cargo-test` runs on the cluster and CI's Linux leg skips on it

## Question

With t32's decision and t33's cache, declare relais's `cargo-test` for
`x86_64-linux` on the cluster, have the signer sign its pass, and confirm
CI's `test (ubuntu-latest)` leg skips on that signature.

## Look at

- relais `greengate.conf` (`skip cargo-test` since #807, ADR-0100) and
  `.github/workflows/ci.yaml` test and sign jobs, `scripts/ci-platform-plan.sh`.
- greengate's detached lane and `cluster sign --watch`.
- relais follow-ups f63 (why no leg ever skipped).

## Answer looks like

A merged change and one PR of relais whose Linux test leg shows "skipped, a
signature covers this tree" from `cluster-signer@x86_64-linux`, with the
minutes saved per merge. macOS and Windows legs still run. Also the quota
wait, measured on a lane run while both Job slots are busy and recorded
against the lane timeout (t38, Quota).

## Resolution

gist: relais's `cargo test` is the `x86_64-linux` pre-push gate `cargo-test-linux` on the cluster lane (4 CPU, 8Gi, `tini -s -- cargo test`), signed by `cluster-signer@x86_64-linux`, and CI's `test (ubuntu-latest)` leg skips on that signature; macOS and Windows still run.

- **Declared.** `greengate.conf` has `set executor cluster` and the gate
  `cargo-test-linux` (the id `cargo-test` is the pre-commit declaration
  `amont run --stamp` names, so the Linux gate needs its own). `skip
  cargo-test` stays. The scope adds `greengate.conf` and the CI workflows.
- **Command.** `tini -s -- cargo test`: Argo's emissary is PID 1 in a lane pod
  and leaves orphans as zombies, which failed four process-group tests. CI's
  Linux leg runs that same command (`ci.skip-needs-the-same-command`);
  `scripts/test_ci_platform.py` keeps the two equal. The release guard
  (`ci-release-platforms.sh`) accepts the new id for `x86_64-linux` only.
  `every_worlds_fake_claude_is_the_one_warmed_inode` skips its hard-link
  assertion where `TMPDIR` and `target/` sit on different volumes (a pod).
- **Time.** greengate 6.15.1 on the lane, 2026-12-11: 5m39s (Workflow) for the
  suite, against 7m on CI's Linux leg in PR #841 (6m08s in t35). Saved per
  merge: the Linux leg's runner minutes and its wall time, since the lane runs
  while the author works (rehearse on commit).
- **Quota wait, measured.** Two lane runs started 7 s apart: the first ran
  5m34s; the second's pod was admitted 5m24s after submission (when the 8Gi
  pod freed the sub-quota; Argo retried the refused pod) and finished at
  10m48s. The wait is one suite long and is far below the lane timeout, so the
  accepted wait of t38 holds. A third concurrent gate waits another suite.
- **Proof.** The demo PR of this ticket: its `test (ubuntu-latest)` leg reads
  "skipped, a signature covers this tree on x86_64-linux" with
  `cluster-signer@x86_64-linux` in `sign`.
