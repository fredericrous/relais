---
status: done
branch: prog/homelab-offload/t38-greengate-places-linux-gates
repos: [relais, greengate, homelab]
adrs: [ADR-0104]
ticket: relais:homelab-offload/t38-greengate-places-linux-gates
plan-id: p-01M9HT0Y1MX40FT6B7K71W6N7A
---
# greengate places linux gates

## Review panel

👉 **Decide:** none — approve if one detached sub-quota raise (4Gi to 8Gi) and no namespace raise is the right cost.
📍 relais, greengate, homelab · 5 phases · 3 PRs · 2 releases · next: Phase 1. Panel: backend, lang:rust, platform, tui, unix (all sonnet); codex not run.
**Changed by review:** parse errors and a skip message specified; quota raise ordered before the release; size persisted optionally on the pending record.
**Verdicts:** round 1 5 approve-with-changes; round 2 5 approve-with-changes, 0 high; 10 medium/low carried (wrapper exit-125 test, quota-wait measure and message, rollback order, grammar, `list` fields); words 613 → 870 (x1.42), accepted findings that fix unspecified behaviour; remove 0, merge 0 (one merge rejected).

## Goal

A gate declared `platform=x86_64-linux [cpu=N] [memory=NGi]` rides greengate's
detached cluster lane, runs in a pod of the size it asks for, and the signer
signs its pass as an `x86_64-linux` block (ADR-0104). The laptop never runs
such a gate itself on a non-Linux host, and never lets a cluster token satisfy
its own gate for it (ADR-0015, t20). t34 is left with relais's conf
declaration and the demo PR.

## Non-goals

Not relais's conf (t34). Not the synchronous Job executor (`try_run`): a
linux gate does not use it. Not the signer's judging: `judge_workflow` checks
the Workflow's shape, the pod's image digest and its exit, never the gate's
platform, and the block's platform is the constant `x86_64-linux`.

## Code review

- relais: none — markdown only
- greengate: backend, lang:rust, unix, tui
- homelab: backend, platform

## Decisions

- **Two predicates.** `rides_cluster` (any and linux): the lane may run the
  gate and the signer signs it `x86_64-linux`. `is_platform_any` (any only):
  a cluster token may satisfy this laptop's own gate. `token` (laptop
  satisfaction: `stamped_on_tree`, `covered_at_head`) stays any-only;
  `token_from` (the pod identity the lane records) takes both.
- **Size is declared on the line**, not configured: `platform=x86_64-linux
  cpu=4 memory=8Gi cargo test`. Defaults 2 and 4Gi (today's pod). A malformed or out-of-bounds `cpu=`/`memory=` (also `8G`, a size without the platform, a duplicate) is a parse error that names the line and gives a corrected example. Sidecar CPU needs no allowance: the `LimitRange` limits containers, not the pod, and `wait` takes 100m of the 8 CPU quota. The bounds are the
  homelab `LimitRange` maximum, 4 CPU and 8Gi. The Workflow's `main` gets
  `memory` less Argo's 256Mi `wait`, so the pod totals what was asked.
- **Pod environment.** A linux gate's container gets `TMPDIR=/cache/tmp` (t35: beside
  `target/`) and its argv is wrapped `sh -c 'mkdir -p -- "$TMPDIR" || { echo "greengate: cannot create $TMPDIR" >&2; exit 125; }; exec "$@"' sh <argv>`,
  so the gate stays PID 2 in the foreground under tini; a failing `mkdir` prints `greengate: cannot create $TMPDIR` and exits 125 rather than looking like a gate failure. `any` gates are unchanged.
- **Local run.** On a non-Linux host a linux gate is not run: it says so and is
  inert (commit) or skipped (push). It is never stamped as passed by the laptop. The skip exits 0, prints one line to stderr (`greengate: <id> skipped: needs x86_64-linux, this host is <os>; the cluster lane runs it`), and counts as skipped, never passed.
- **ADR-0100 skip.** t34 declares a pre-push `cargo-test platform=x86_64-linux`
  and drops relais's `skip cargo-test`: the skip removes the gate from the
  rehearsal's scope, so the detached lane (which takes only pre-push gates in
  scope) would never see it, and CI's attest step looks for the id
  `pre-push-cargo-test`. Narrowing the skip keeps one id and one declaration.
- **Quota: raise one number, accept the wait.** The `gate-detached` quota is
  `limits.memory: 4Gi`, one pod; an 8Gi pod would never be admitted. It goes to
  8Gi (homelab). The namespace quota stays 12Gi (wk-3's headroom arithmetic is
  unchanged): 8Gi detached plus one 4Gi Job pod; a second Job pod waits, and so
  does CPU (4 + 2 + 2.1 of 8). The lane retries a quota-refused pod until its timeout. With both Job slots busy an 8Gi detached pod can wait as long as Jobs keep refilling: that wait is measured, and the gate's timeout stays above it. Waiting costs a minute; more memory takes wk-3's
  headroom above llamacpp's ceiling.
- **Signer.** No bump: `sign.rs` is untouched except a test. The Workflow keeps its
  templates, annotations and task names, which is all the signer reads.

## Verification

Greengate's tests: the line parses (sizes, bounds, errors), the predicates split
(a linux gate is a lane gate and not a laptop-satisfying one), the Workflow template carries the
requested resources and `TMPDIR`, a default `any` gate's Workflow is byte-for-byte
as before, and a throwaway fixture gate `platform=x86_64-linux cpu=4 memory=8Gi`
is selected by `eligible`, sized as declared, and its pass signs as
`x86_64-linux` (`sign.rs` test). On a non-Linux host the skip exits 0 with empty stdout and no stamp. The fixture's Workflow is created on the cluster and `kubectl get pod` shows `main` at 4 CPU and 7936Mi, `TMPDIR=/cache/tmp`, and the block signs `x86_64-linux`. Then the built binary is run on that fixture
(`greengate list --json` shows the declaration).

## Phases

- [x] Phase 1 — parse and predicates (an explicit `RunsOn::Linux` arm in `gate_identity.rs`; a parse error and a test for each bad size, and for linux with `fix`, `files` or `index`; one gate with `token_from` Some and `token` None): `crates/greengate-runtime/src/manifest.rs`, `crates/greengate-runtime/src/cluster.rs`, `crates/greengate-runtime/src/gate_identity.rs`
- [x] Phase 2 — the lane (the size is persisted on `pending::Gate` as optional `cpu`/`mem_gib`; `parse_gate` defaults a missing key, with an old-record test): `crates/greengate-runtime/src/cluster/detached.rs`, `crates/greengate-runtime/src/cluster/detached/pending.rs`, `crates/greengate-runtime/src/cluster/detached/workflow.rs`, `crates/greengate-runtime/src/cluster/detached/sign.rs`
- [x] Phase 3 — docs and changelog: `docs/`, `changes/linux-platform-gates.md`
- [x] Phase 4 — homelab `kubernetes/homelab/apps/greengate-gates/quota.yaml` (merged and reconciled before Phase 5 installs the release; the comments at its top and by the detached quota are updated to 8Gi, `main` 7936Mi)
- [x] Phase 5 — release, install, pin the Mac's image, close the ticket: `docs/programmes/homelab-offload/t38-greengate-places-linux-gates.md`

### 🧑 Your steps

none.

## Shipped differently

The skip line is `greengate: <id> skipped: needs x86_64-linux (host: <os>)` and the `list --json` field is `memory_gib`, not `memory`.

## Full reviews (reference)

Round 1 and 2 verdicts: backend, lang:rust, platform, tui, unix, all approve-with-changes. Round 2 carried into implementation: test the wrapper (exit 125, spaces in argv, unwritable TMPDIR); print `waiting for cluster quota` on the first refusal and record the measured wait, with the lane timeout a stated multiple; prove `limits.memory` 8Gi live before the release; `list --json` fields `platform`, `cpu`, `memory`; accepted grammar `cpu=1..4`, `memory=1Gi..8Gi`; rollback reverts t34's declaration, then the quota; the skip prints once per gate on stderr and a test asserts no stamp.

<!-- panel: repos=relais,greengate,homelab adds=cli reviewers=backend,lang:rust,platform,tui,unix body-sha=792fc6a90c62 -->
