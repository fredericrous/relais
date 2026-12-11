+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greengate", "homelab"]
+++
# greengate places, sizes and signs an `x86_64-linux` gate on the cluster

## Question

t34 stopped before any code because greengate cannot run relais's
`cargo-test` on the cluster yet. Give greengate what ADR-0104 allows: a gate
declared `platform=x86_64-linux` rides the cluster lane, runs in a pod of the
size it asks for, and the signer signs its pass as an `x86_64-linux` block.
Release it and install it, so t34 is left with relais's part: the conf
declaration, the same command as CI (`ci.skip-needs-the-same-command`: CI
runs plain `cargo test`, t35 measured `--no-fail-fast`), and the demo PR.

## Look at

- t34's `## Handoff`, on branch `prog/homelab-offload/t34-cargo-test-cluster-gate`
  (commit 51fc5723f): the call sites and the probes behind them.
- greengate `greengate-runtime/src/manifest.rs` (`RunsOn::{Here, AnyPlatform}`,
  `platform=` parsing), `cluster.rs` (`is_platform_any` and its callers,
  the hard-coded `MEMORY 4Gi` and `CPU_LIMIT 2`, and the detached Workflow
  pod template, which must size the same way), `detached.rs` `eligible()`,
  `sign.rs` `judge_workflow`.
- Split the predicate in two. One says the cluster may run the gate and sign
  it `x86_64-linux` (any and linux). The other says a cluster token may
  satisfy this laptop's own gate (any only: t20, ADR-0015). A linux-bound gate
  never runs locally on a non-linux laptop, but it still rides the lane.
- The ADR-0100 skip: relais's `skip cargo-test` removes the gate from the
  rehearsal's scope, so the detached lane never sees it. CI's attest step
  looks for the id `pre-push-cargo-test`, and the lane takes only pre-push
  gates. Choose between declaring a pre-push `cargo-test ...
  platform=x86_64-linux` and narrowing the skip, or exempting the lane from
  it, and say why.
- t35's pod facts: 4 CPU, 8Gi, `TMPDIR` on the `/cache` volume beside
  `target/`, and the command in the foreground under tini. The quota is 12Gi
  `limits.memory` and 8 `limits.cpu`. One 8Gi pod leaves room for one 4Gi
  gate pod, the detached pod's 4Gi waits until one ends, and 4 + 2 + 2.1
  CPUs fits only by a hair. Decide whether to raise the quota or to accept
  the wait, and say which.
- The gate image this Mac is configured with (`gate-runner:main-6a5cf6b`):
  confirm it is t35's `main-f0f1560` or later.
- Which greengate the signer in `attest-signer` runs, and whether it refuses
  a gate that is not `platform=any` (`sign.rs` `judge_workflow`). If it does, bump the signer image in homelab after the
  release.
- The vendored decisions pack is behind (`greentopo show ADR-0104` fails).
  Run `greentopo add` first.

## Answer looks like

A merged and released greengate change, installed on this Mac, and the
homelab signer image bumped if the probe says it is needed. The proof is a
throwaway gate declared `platform=x86_64-linux` in a test fixture: it is
placed on the lane, sized as declared, and signed as `x86_64-linux`.
