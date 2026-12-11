+++
type = "task"
mode = "afk"
status = "open"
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
