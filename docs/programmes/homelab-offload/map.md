+++
status = "approved"
approved = "2026-12-13"
+++
# Relais runs on the homelab

## Destination

relais places worker runs, and amont places gates (those declared
`platform=any`, and `x86_64-linux` ones such as relais's `cargo-test` once
t32 amends ADR-0073, the person's choice of 2026-12-10), on the laptop or
the homelab cluster. Cluster runs stay under CPU, RAM, slot and token caps,
and their sandbox adapts automatically above a fixed floor. The laptop's load
drops by the target the laptop-load baseline sets, and this runs in
production.

## Notes

- Repositories: relais (owner), homelab, amont. Every session reads the
  `worktree-task` skill; homelab work also reads `forgejo-recipes`.
- The person's answers (2026-10-31): both whole runs and heavy checks move,
  chosen per task; usage control is cluster CPU/RAM caps, concurrency slots,
  a token/cost budget and a laptop-load threshold; the sandbox improves
  itself fully automatically; the end point is production.
- Workers today: every dispatch is a native Claude Code subagent inside the
  person's session (`adapter/native.rs`, `admission/native.rs`); `claude -p`
  was deleted in #173. `Backend`/`Harness` (`backend.rs:487`) is the only
  launcher seam.
- The old sandbox (`git show 07ed5c5f^:crates/relais/src/sandbox/`) was
  Claude Code's own `sandbox` settings: credential floor, probe and
  verification store, dispatch gate, denial report. Its improvement loop was
  manual (#164, #170).
- Decisions that bear on this: ADR-0001 `routing.session-model`, ADR-0009
  `workspace.local-reuse`, ADR-0010 `execution.resource-budgets` (unchanged by
  this programme), ADR-0003 `learning.automatic-promotion` (the model for the
  sandbox loop, which needs its own record), decisions:ADR-0045 (holdouts the
  writer cannot reach), decisions:ADR-0051 `harness.tool-boundaries` (amont
  owns host slots).
- Cluster facts: wk-4 down, wk-3 reserved for AI work (relais may use it under quota, t19), Forgejo `ci` pool cut
  to 2, CephFS slow on small files (use node-local ephemeral storage), gate pods run on plain containerd with no gVisor or Kata; actors run on gVisor in `substrate-workers` (PSA privileged, root, as Substrate installs it), where the floor is the egress gateway's allowlist and the actor's lack of token, secrets and hostPath, and denials read from `atenet-egress`'s log, not Hubble (t46), Tetragon detect-only, Cilium default-deny egress templates
  in `apps/kubeopencode/`, mirrors for npm, Go and images, and a crates proxy since t33 (homelab #1604).
- Since relais#370 (2026-11-01), every check runs as `amont run --stamp <gate>`, and amont owns gates and stamps (ADR-0051). Who runs a gate remotely is t21, and the Destination's "relais places each run" is restated once t21 decides.
- Branch convention: the programme skill names ticket branches
  `prog/<slug>/<id>`, but amont's push gate rejects a `prog/` prefix
  (`amont-runtime/src/vocabulary.rs:81`). Until that is reconciled, ticket
  sessions use `docs/homelab-offload-<id>`.
- The person, 2026-11-07: worker pods reach Claude, Codex and Qwen through a CLIProxyAPI and its management center (router-for-me/CLIProxyAPI, Cli-Proxy-API-Management-Center) run on the homelab, as the Mac does today on 127.0.0.1:8317; t03 is amended.
- Plan that charted this map: `docs/plans/2026-10-31-relais-runs-on-the-homelab.md`.
- **2026-11-11 review.** A review of greengate (formerly amont) and relais
  corrected this map: `cargo-test` passes on Linux in CI for both repositories
  (t23); the detached lane takes only pre-push gates and was never enabled
  (t15, t26); the signing decision was reopened and closed again (t25); the relais coordinator is
  portable to Linux but a run is bound to a live Claude Code session and to one
  host (t02). Names: greengate 4.0 (a local branch, not yet on origin) renames
  `amont.cluster.*`, `AMONT_*` and the `amont-gates` namespace; tickets here
  keep the old names until it ships.
- **Related programme:** agents-many-nodes (homelab repository,
  `docs/programmes/agents-many-nodes/`) takes the longer goal of sessions and
  runs on several nodes, including a Coder workspace. Its tickets decide where
  the coordinator lives, so t02, t08, t11, t16 and t17 here should be read
  against it. Its tickets are prefixed `an-` (an-t01 to an-t07), so a bare
  `tNN` in this map always means a ticket here. It depends on t24 (the live
  proxy test) and t30 (the Mac reaching the proxy off-LAN), which stay open
  here. The pod signing key (t25, closed again 2026-11-11) defers to its an-t07, which owns the
  node identity and signer design, so keep one key model across both.

## Decisions so far

- [Which laptop-load signal and rules choose the place for each run](t08-placement-policy.md): `load5 / ncpu` on the laptop leaves at 0.75 or more and returns below 0.5, and a slot wait over 60 s also sends an eligible run away; `platform=any` gates in opted-in repositories move only above that signal, `x86_64-linux` gates always run on the lane or defer to CI and never run on the laptop, and worker runs wait for t02; order laptop, cluster lane, an agents-many-nodes node, then wait on the laptop; status prints `place <laptop|cluster|node|deferred> [<name>]  reason <code>: <detail>`. *(decided-by agent, ADR-0080, reopenable.)* This supersedes greengate ADR-0016's executor order for `platform=any` gates, which greengate's follow-up records. Recording and printing the place is [t40](t40-place-on-each-run.md); greengate's caller and superseding record are [t42](t42-greengate-places-by-the-signal.md); [t41](t41-revisit-placement-thresholds.md) closed on 2026-12-14 keeping all three values (0.75, 0.5, 60 s), since no placed run existed to measure t13's targets against; it reopens once placed runs exist for a working week.
- [relais `cargo-test` runs on the cluster and CI's Linux leg skips on it](t34-cargo-test-cluster-gate.md): the pre-push gate `cargo-test-linux` (`platform=x86_64-linux`, 4 CPU, 8Gi, `tini -s -- cargo test`) runs on the lane in 5m39s, is signed by `cluster-signer@x86_64-linux`, and CI's `test (ubuntu-latest)` leg skips on it (#841's last run: the job took 37 s, read from its start and end times, against about 7 min); macOS and Windows still run. A second concurrent run waits one suite (5m24s) for the 8Gi quota, well inside the lane timeout.
- [`greengate land` publishes the cluster block for a gate the laptop skips](t39-land-publishes-cluster-block.md): with the in-cluster signer, greengate 6.15.1 publishes every filed block that verifies for the pushed tree; it never satisfies the laptop's gate (ADR-0015). npm got it as 6.15.2 (relais follow-ups f81).
- [greengate places, sizes and signs an `x86_64-linux` gate](t38-greengate-places-linux-gates.md): greengate 6.15.0 reads `platform=x86_64-linux [cpu=] [memory=]`, the lane runs it with `TMPDIR` beside `target/` under tini, and the unchanged signer signs it `x86_64-linux`; the detached quota is 8Gi (homelab #1630) and a busy-slot wait is accepted; t34 measured it at 5m24s (see above).
- [relais `cargo test` passes in a gate pod sized for it](t35-gate-image-runs-relais-tests.md): with procps, make and git 2.47 in `gate-runner` and a 4 CPU, 8Gi pod, 3,786 tests pass in 285-297 s against CI's 368 s; 2 CPU takes 432 s. The gate must set `TMPDIR` beside `target/` and run in the foreground under tini.
- [A gate pod's first DNS lookup waits on a denied resolver](t36-gate-pod-dns-first-lookup.md): the gate egress policies open host port 53 for node-local-dns; a first lookup answers in 3-7 ms, down from 35 s (homelab #1623).
- [wk-3 preempts gate pods for runner pods](t37-gate-batch-preempted-on-wk3.md): heavy runner pods ran at priority 0 above `gate-batch` (-500); a `ci-heavy` class at -700 makes them wait behind gate pods (homelab #1622). Not yet seen live through a heavy burst.
- [How a cold pod builds a Rust gate without a full rebuild, measured](t33-rust-cache-measured-build.md): the crates proxy and a per-slot `target/` volume on wk-3 cut a warm compile to 12 s from 1m52s; a 2-CPU pod still takes 8.3 min for `cargo test` against CI's 6m08s, and 82 tests fail for missing tools (t35). The quota note (only `gate-batch` pods are admitted) is how the cluster works, and the mode-777 `/cache` is harmless while every gate pod runs as uid 1000, so neither is a ticket.
- [Amend ADR-0073: the cluster signs platform-bound `x86_64-linux` gates](t32-cluster-signer-platform-bound-gates.md): ADR-0104 (decisions#563) supersedes `ci.cluster-attestation-signer`; such a signature covers only CI's `x86_64-linux` leg.
- [How a cold pod builds a Rust gate without a full rebuild](t31-rust-build-cache.md): a cargo registry proxy as the one egress host plus a per-slot `target/` volume on wk-3's local-path disk; sccache and an Argo artifact cache wait.
- [Which gates are platform-independent](t23-gate-platform-inventory.md): no built-in Rust gate may declare `platform=any` today; fmt and clippy may once re-declared as a line; `cargo-test` goes to the cluster as an `x86_64-linux` gate (t32 to t35, t34).
- [What loads the laptop, and what counts as done](t13-laptop-load-baseline.md): working-hours median load15 10.7 (p90 29.6) on 12 CPUs; target median at most 6, p90 at most 15, relais-plus-cargo CPU-seconds down 50% and slot waits below 40% of runs.

- [Does the Mac reach the homelab proxy from anywhere, before the cutover](t30-mac-reaches-homelab-proxy.md): yes, off-LAN over Headscale on cellular, nothing more needed (the person tested it, 2026-11-11); the LAN leg, latency and the cluster-down case were not reported; t12's apiserver VIP route stays unproven.
- [How the CLIProxyAPI auth volume is backed up and restored](t29-cliproxy-auth-backup.md): the existing Velero daily/weekly/monthly schedules with `cliproxy` added; a restore assumes fresh sign-ins because refresh tokens rotate; off-site data copy and a drill go to the deploy plan.
- [Which proxy owns each OAuth account once the homelab runs one](t28-oauth-account-owner.md): the homelab proxy holds every account and the Mac points at it, its own proxy stopped (the person, 2026-11-07); cutover never runs both; the off-LAN path (t30) is confirmed by the person, 2026-11-11.
- [How CLIProxyAPI and its management center run on the homelab](t27-cliproxy-on-homelab.md): upstream `eceasy/cli-proxy-api` by digest, one replica on an RWO PVC (refresh rewrites the OAuth files), per-consumer access keys from Vault, the bundled panel with management not routed, `cliproxy` namespace egress to Anthropic/OpenAI/the LiteLLM gateway; deployed since (the proxy runs on the homelab).
- [How work handed to the cluster outlives the laptop](t26-execution-service.md): two lanes; commit-blocking gates keep the kubectl executor, everything else becomes an Argo Workflow (already installed) fed by a Forgejo snapshot (real parent) or a pull-mirror; Argo holds slots, cancel and 7-day results; the laptop stays the only signer and collects on wake (t25 reopens with worker pods); next: a build plan.
- [Where the pod's attestation signing key lives](t25-pod-signing-key.md): *(amended 2026-11-11)* no key in a pod; short term one in-cluster signer with no inbound endpoint (an-t07, homelab repo) signs from Kubernetes-recorded facts read again at signing time; one Job per gate; Job-create fenced; the image digest in the signed block is deferred.
- **Build:** the in-cluster signer, after the detached lane is turned on (its Phase 1 is this programme's detached-runs Phase 3): homelab `docs/plans/2026-11-11-attest-signer.md`, approved 2026-11-11.
- [Which slice ships first and alone](t15-first-slice.md): amont runs `platform=any` gates (lint, types, cycles) on wk-3, one Job per gate, laptop-signed; enabled after the t13 window. *(2026-11-11 review: never enabled, and as planned it cannot run: the detached lane takes only pre-push gates and relais's cycle gates are pre-commit. See t15.)*
- [Which tool runs a gate on the cluster](t21-remote-runner-owner.md): amont, behind a `platform=any` gate and a per-repo opt-in; the pod returns a signed attestation; relais keeps calling `amont run --stamp` (architect seat).
- [Who owns the cluster lease protocol](t18-cluster-lease-owner.md): amont, in a new std-only crate relais links for worker pods.
- [How amont earns and signs a stamp for a tree a pod verified](t22-stamp-from-remote-run.md): it doesn't stamp (ADR-0015); the pod's signed attestation counts on the laptop only for gates declared `platform=any`; it amends ADR-0015 and adds a decisions ADR beside ADR-0041.
- [Is "every dispatch native" amended for remote runs](t01-native-dispatch-amendment.md): only when worker pods land (t02), by a relais ADR; a pod worker is relais's own worker.
- [Which credential a pod uses, and where the token budget is enforced](t03-credentials-billing.md): *(amended 2026-11-07 by the person)* worker pods call a homelab CLIProxyAPI with a proxy access key; the OAuth tokens stay in the proxy; spend capped by relais's ledger (per ledger, so per node); t27 and t28 are closed and t24 is the remaining live test.
- [What the automatic loop may never widen](t09-sandbox-floor.md): PSA restricted, non-root, no token automount, no secrets or hostPath, world, vault and the apiserver denied; the loop only tightens.
- [May relais pods run on wk-3, or does offload wait for wk-4](t19-wk3-for-relais.md): yes, under quota and `relais-batch` priority (the person, 2026-10-31).
- [May a stamp earned in a Linux pod satisfy the laptop's gate](t20-stamp-platform-rule.md): per gate; platform-independent gates only (the person, 2026-11-01).
- [How relais on the laptop reaches the cluster API off-LAN](t12-laptop-cluster-path.md): the VIP 192.168.1.65:6443 (off-LAN via the Headscale 192.168.1.0/24 route is unproven: the macOS Tailscale build installs no route; live test open for t02/t17), as SA `relais/relais-coordinator` with a short bound token in Keychain via an exec plugin; a namespaced Role.
- [Which denial signals a pod produces, and how they map onto the old denial report](t10-pod-denial-signals.md): Hubble DROPPED flows per run-labelled pod under default-deny egress are the one verified (network) signal; Tetragon is suspected context; no seccomp audit or gVisor; no bwrap in the pod.
- [What capacity relais gets on the cluster without starving the services or Forgejo runners](t05-cluster-capacity.md): almost none outside wk-3 until wk-4 returns; the binding limit is OSD disk I/O; a `relais` namespace with a 4 CPU / 8Gi / 8-pod quota, `relais-batch` priority -500 non-preempting, emptyDir scratch.
- [How a worktree gets into a pod and a patch comes back](t04-worktree-transport.md): a git bundle of an immutable snapshot commit plus a manifest; the result is rebound by sha and digest; Forgejo push optional, rsync rejected.
- [What launches a worker in a pod](t02-remote-launcher.md): the first remote worker runs on the cluster as a native subagent of a headless Claude Code session with the relais plugin in an Agent Substrate actor, started by agents-many-nodes' `RELAIS_LAUNCHER` (an-t42); relais builds no pod `Backend`, so every dispatch stays native and t01 needs no amendment; t04 and t18 have no user on this path until a run is dispatched across hosts. Open: [t45](t45-caps-on-the-atespace.md), [t46](t46-sandbox-floor-on-gvisor.md). Closed: [t47](t47-actor-image-hook-and-run-wait.md) (the actor image enforces spawns with relais's PreToolUse hook and waits for a run in a Stop hook; the hold shown on a 6 m 47 s run in [t50](t50-actor-hold-shown-on-long-run.md), closed: the session outlived its turn by about 6 m 51 s with nothing waking it; the hook's own log was not captured). *(decided-by agent, ADR-0080, reopenable.)*
- [The t09 floor and t10 denial signals in a gVisor actor](t46-sandbox-floor-on-gvisor.md): measured live 2026-12-19. PSA restricted, non-root and dropped caps are not held as settings (the worker pod is privileged, the actor is uid 0 in gVisor's sandbox); no token, secrets or hostPath is held in the actor, and world, vault and the apiserver are denied by a per-actor egress allowlist stronger than t09's. Hubble sees only `worker -> atenet-egress` and no drop, so t10's signal does not read per actor; the per-actor signal is the `atenet-egress` log, where a denial is a JSON line (a `chain":"denied"` clienthello, or a `status":403` with no upstream), not a `code=403` line, and a denied name is NXDOMAIN with no log line. Closed: [t51](t51-actor-denials-from-gateway-log.md) (the gateway log as t10's actor source: denials verified, names suspected, never Complete; read by one `kubectl logs` call under a Role not yet applied), [t62](t62-actor-denial-source-parser.md) (`relais::actor_denials::read`, a pure parser of the gateway log for one actor's SAN, with t51's Unknown conditions; no consumer until t63), [t64](t64-probe-denied-name-and-wide-rule.md) (probed 2026-12-22: every denied name that must be resolved is NXDOMAIN with no line in any log; a non-HTTP attempt over TCP leaves a `chain":null` `NR` clienthello or a `status":400` `http1.codec_error` line, which `actor_denials` does not count yet, and UDP and ICMP leave none; a wide rule is not visible in the log, so width is checked on the EgressPolicy; the worker's Cilium `egressDeny` is no second barrier, the EgressPolicy is the only one, and a wide `https` or `tlsPassthrough` rule carries TLS to the apiserver). Open: [t63](t63-coordinator-reads-gateway-log.md), [t65](t65-actor-denials-typed-and-loud.md), [t66](t66-actor-denials-feature-file.md), [t67](t67-actor-denials-count-non-http.md); and t11 restates the actor floor. *(decided-by agent, ADR-0080, reopenable.)*
- [A relais run's grant survives adding `origin` in an actor](t43-actor-grant-keyed-on-origin.md): relais keeps keying on `origin`, since a grant that survived adding `origin` would let any later `git remote add origin <url>` inherit a review made for a directory; the grant is baked with `origin` set instead (an image change, filed in the homelab follow-ups, t139). *(decided-by agent, ADR-0080, reopenable.)*
- [How an actor's usage survives the actor](t44-actor-usage-out-of-actor.md): per-node ledgers stay and an actor's spend reaches the laptop through the shared counter (`shared_state = "external"`), which `daily_spent` reads on every node; no rows are pushed, and the actor's per-run rows die with it. Open: [t48](t48-actor-image-shared-state-primary.md) (a primary in the actor image), [t49](t49-orchestrator-ceiling-counts-actor-sessions.md) (the orchestrator ceiling counts actor sessions). *(decided-by agent, ADR-0080, reopenable.)*
- [How remote capacity becomes a slot kind](t07-slot-model.md): *(superseded by t21, now closed: verification now runs through `amont run --stamp`; t14's result contract feeds t22)* a `ClusterJob` class in a `Cluster` cap group (`CapGroup::Remote` renamed `ModelApi`), counted by one Kubernetes Lease per slot, about 60 s TTL renewed by the coordinator, reaped on expiry; amont-slots stays host-only.
- [How a heavy check runs in a pod and returns its outcome and logs](t14-remote-heavy-checks.md): *(superseded by t21, now closed: verification now runs through `amont run --stamp`; t14's result contract feeds t22)* a remote executor replaces only spawn and wait; verdicts bound to tree, image digest and toolchain; same executor for base and candidate; holdouts stay on the host in v1.
- [Can litellm per-key budgets cap Claude spend, and does Claude Code run through it](t06-litellm-budgets.md): not today; dollar per-day caps per key only, per-run needs an in-cluster minter, and the route lacks `/v1/messages`; live test before t03.

## Not yet specified

Open tickets, as of 2026-12-11 (`relais programme frontier` lists
the ones with no open blocker):

- [t11](t11-auto-adjust-loop.md), [t16](t16-remote-run-visibility.md),
  [t17](t17-remote-failure-fallback.md): worker pods and placement, now to be
  read against t02's actor path (t11 adapts the actor's floor, t16 shows the
  launcher's log and the actor's ledger, t17 falls back through
  `RELAIS_LAUNCHER_RESUME`). They assumed the laptop is the controller. The programme agents-many-nodes (homelab
  repository) decides where sessions and the coordinator live; revisit these
  against it before working them.
- [t63](t63-coordinator-reads-gateway-log.md) (homelab): the coordinator's grant to read the gateway log, the Role as drafted or a narrower path, once t02 names the identity.
- [t65](t65-actor-denials-typed-and-loud.md) (relais): t62's unfixed review findings: count skipped lines, keep verified under Unknown, typed reasons and a three-state time, two tests.
- [t66](t66-actor-denials-feature-file.md) (relais): a `features/` file mapping `actor_denials.rs`.
- [t67](t67-actor-denials-count-non-http.md) (relais): count t64's non-HTTP refusals (`chain":null` `NR`, `status":400` `http1.codec_error`) and `bad address` in `actor_denials`.

## Handoff

2026-12-19, drained (nothing runs, nothing is ready). Two tickets stay
open, so the programme stays `approved`.

- Done: t02 (worker runs in an actor), t24, t45, t46, t47, t49, t50 and t51
  closed, as did t16 and t17. relais's `cargo test` runs on the cluster and
  CI's Linux leg skips on its signature (t34, t31 to t39, since 2026-12-11).
  Placement thresholds (t41) kept 0.75, 0.5 and 60 s.
- Held:
  - [t48](t48-actor-image-shared-state-primary.md): relais-fabric's primary has
    no spend counter (`daily_spent` and `spent_between` answer `None`), so an
    actor's settle cannot be read back. Needs the spend slice in
    relais-fabric, an-t152's agent grants and `relais-private` (an-t138) in
    the actor image. Retry once the spend slice lands.
  - [t11](t11-auto-adjust-loop.md): a person-led grilling (`mode = "hitl"`),
    so no tick runs it. All its blockers (t02, t09, t10, t51) are closed.
- The person's steps:
  1. Run t11 with them: the adapting loop, its rollback and evidence
     threshold, restating the actor floor from t46.
  2. Answer the open question under Out of scope (does the `node` place of t08
     cover remote worker runs, or is that agents-many-nodes').
  3. Watch for the relais-fabric spend slice; then reopen t48.
- Unobserved: t37's `ci-heavy` change has not been seen through a heavy-runner
  burst with a `gate-batch` pod on wk-3 (no `Preempted` event on a gate pod is
  the check). Also `atenet-router` has been unready since 2026-12-16 (t45).
- Lessons:
  - A held ticket's report is in the launch record's `result`
    (`~/.local/state/relais/launches/<session>.json`). The ticket's Handoff
    section can be stale from an earlier hold.
  - A full disk ends a ticket session silently: its launch record is empty.
    Check `df -h /` before a Rust-heavy drive.

## Out of scope

- Placement on an agents-many-nodes node (the `node` place of
  [t08](t08-placement-policy.md)): past the Destination, which names the laptop
  and the homelab cluster. The homelab programme agents-many-nodes decides it.
  t02 (2026-12-17) runs a remote worker as a session in an actor, which t08
  calls the `node` place. Whether that line still holds for worker runs, or a
  remote worker run is left to agents-many-nodes, is the person's call: asked,
  not yet answered.
