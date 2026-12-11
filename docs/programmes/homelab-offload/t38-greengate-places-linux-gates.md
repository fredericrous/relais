+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: greengate 6.15.0 places, sizes and signs `platform=x86_64-linux` gates on the cluster lane, installed here; t34 is left with relais's conf and the demo PR.

- **Change.** greengate #677 (feat) and #678 (release), tag `v6.15.0`, installed
  by `brew upgrade` (`greengate --version` 6.15.0). A line reads
  `platform=x86_64-linux [cpu=1..4] [memory=1Gi..8Gi] <command>` (defaults 2 and
  4Gi); `list --json` shows `platform`, `cpu`, `memory_gib`. Two predicates:
  `rides_cluster` (any and linux: the lane runs it and the signer signs it
  `x86_64-linux`), `is_platform_any` (any only: a cluster token may satisfy this
  laptop's own gate, ADR-0015). A non-Linux host skips a linux gate with one
  stderr line, exit 0, never stamped. The pod gets `TMPDIR=/cache/tmp` and the
  command runs in the foreground under tini through an `sh` wrapper (exit 125 if
  `mkdir` fails).
- **ADR-0100 skip.** t34 declares a pre-push `cargo-test platform=x86_64-linux
  ...` and drops relais's `skip cargo-test`: the skip removes the gate from the
  rehearsal's scope, so the lane (pre-push gates in scope only) would never see
  it, and CI's attest step looks for `pre-push-cargo-test`. One id, one
  declaration. A rehearsal also runs only gates whose scope matches the changed
  files, and the lane needs `set executor cluster` in the trusted conf.
- **Quota.** Raise only the detached sub-quota, `limits.memory` 4Gi to 8Gi
  (homelab #1630); the namespace stays 12Gi. One 8Gi pod plus one 4Gi Job pod
  fit; a second Job pod waits, and CPU (4.1 + 2 + 2 of 8) is the same. The wait
  is accepted, not removed: Argo retries a quota-refused pod until the gate's timeout. Not measured here: holds-until t34's first `cargo test` run on the lane while both Job slots are busy, which records the wait against the lane timeout.
- **Image.** The Mac was on `gate-runner:main-6a5cf6b`; its global
  `greengate.cluster.image` is now t35's `main-f0f1560@sha256:0e3577af...`, the
  homelab's own pin.
- **Signer.** No bump. `judge_workflow` reads shape, image digest and exit, never
  the platform; the in-cluster signer (greengate 4.11.0) signed the probe as
  `platform x86_64-linux` unchanged.
- **Proof (2026-12-11, live).** A throwaway repo with `pre-push linuxprobe
  *.txt block platform=x86_64-linux cpu=4 memory=8Gi uname -m` and `set
  executor cluster`: `greengate rehearse --cluster` submitted it; the pod's
  `main` had limits cpu 4, memory 7936Mi and `TMPDIR=/cache/tmp`, `wait` 256Mi
  (the 8Gi pod was admitted, so the 8Gi quota is live); the Workflow succeeded;
  `greengate cluster collect` found the signer's ConfigMap block `platform
  x86_64-linux`, `gates pre-push-linuxprobe`. On the laptop (macOS) the same fixture printed one stderr line, `greengate: pre-push-linuxprobe skipped: needs x86_64-linux (host: macos)`, and the rehearsal still passed (exit 0, nothing on stdout, no stamp). `greengate list --json` on the fixture showed `platform` `x86_64-linux`, `cpu` 4, `memory_gib` 8.
  The fixture repo had no `allowed_signers`, so greengate refused the block for
  that repo; relais's CI lists `cluster-signer@x86_64-linux` already (t32).
- **For t34.** The snapshot remote needs a repo under `greengate-snapshots/`;
  only `relais` exists there, so the proof borrowed that name. A first attempt
  with a quoted `sh -c "..."` command failed on its own quoting, not on the lane.

Follow-up: measure the quota wait at t34's first lane run (see Quota).
Shipped differently from the plan: the skip line reads `skipped: needs
x86_64-linux (host: <os>)` and the `list --json` field is `memory_gib`; the
changelog states what shipped.
