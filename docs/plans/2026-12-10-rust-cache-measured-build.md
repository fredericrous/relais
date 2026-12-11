---
status: done
branch: prog/homelab-offload/t33-rust-cache-measured-build
repos: [relais, homelab]
adrs: []
ticket: relais:homelab-offload/t33-rust-cache-measured-build
plan-id: p-01M9GZPGMWYMCY711NHDA54VEH
---
# Rust cache measured build

## Review panel

👉 **Decide:** none — approve if a plain nginx caching proxy is acceptable for the cargo mirror.
📍 relais, homelab · 3 phases · 2 PRs · next: Phase 1 (proxy, egress). Panel: backend, platform (sonnet-5-5).
**Changed by review:** both CNPs get port 8080 and the proxy label in the deny list; nginx bound, lock and stale rules; checkout goes by `kubectl cp`.
**Verdicts:** 2 approve-with-changes, round 2 approve-with-changes; 5 carried; words 424 → 596 (×1.41, fixes to wrong or unverifiable statements); remove 0, merge 0.

📄 Full reviews: [2026-12-10-rust-cache-measured-build.reviews.md](2026-12-10-rust-cache-measured-build.reviews.md)

## Picture

```
 gate pod (wk-3, greengate-gates)
   cargo --> crates.packages.svc:8080 (nginx cache, local-path PVC)
                 |--> index.crates.io / static.crates.io (only this pod)
   target/ on gate-cache-N (local-path, no OSD I/O)
```

The picture shows a gate pod fetching crates only through the proxy and keeping its build output on wk-3's local disk.

## Goal

Deploy t31's chosen cache (a cargo registry proxy plus a per-slot `target/`
volume on wk-3's local-path disk) in the homelab, give the gate-runner image
the pinned Rust toolchain, and measure relais's `cargo test` cold and warm in
a wk-3 pod against the laptop and CI's Linux leg. The measured table and the
verdict on t34 go into t33's Resolution.

## Non-goals

- No gate runs on the cluster yet (t32 and t34).
- No sccache, no Argo artifact repository (t31 rejected them for now).
- No change to the laptop's gates.

## Code review

- relais: none — a docs-only change to one ticket file.
- homelab: platform (Kubernetes manifests, Cilium policy, Dockerfile)

## Behaviour

- `crates.packages.svc:8080` serves a cargo sparse index and `.crate` files,
  caching both on a local-path volume bounded by nginx `max_size` and `inactive` (local-path does not enforce the PVC size), with requests and limits set; only that Deployment reaches
  `index.crates.io` and `static.crates.io`. It uses `proxy_cache_lock`, `proxy_cache_use_stale`, a short TTL for index files and a long one for `.crate` files, and logs `$upstream_cache_status`. The Deployment is pinned to talos-wk-3-gpu by nodeSelector with `strategy: Recreate`, since its local-path PVC binds to one node; a wk-3 outage takes the rebuildable cache offline, accepted.
- Gate pods in `greengate-gates` may reach that one proxy and nothing else new: in BOTH CiliumNetworkPolicies (Job lane and Workflow lane) port 8080 is added to the packages allow, and the proxy's `app` label is added to the `NotIn [verdaccio, proxpi]` packages deny, since the deny beats the allow.
- The gate-runner image carries rustc/cargo/rustfmt/clippy `1.94.1`, `gcc`
  and a cargo `config.toml` replacing crates-io with the proxy (`sparse+http://`). The rustup-init sha256 is pinned, and `CARGO_HOME` is `/cache/cargo`, writable by uid 1000.
- A pod on wk-3 with an unused `gate-cache-N` volume runs relais's
  `cargo test` offline apart from the proxy.

## Phases

- [x] Phase 1 — proxy and egress in homelab:
  `kubernetes/homelab/apps/packages/cratesproxy.yaml`,
  `kubernetes/homelab/apps/packages/kustomization.yaml`,
  `kubernetes/homelab/apps/greengate-gates/cilium-egress.yaml`
- [x] Phase 2 — toolchain in the image: `services/gate-runner/Dockerfile`,
  `services/gate-runner/cargo-config.toml`
- [x] Phase 3 — measure in a wk-3 pod; write the Resolution:
  `docs/programmes/homelab-offload/t33-rust-cache-measured-build.md`

## Decision log

- 2026-12-10 — cache validity: index paths about 5 minutes with use_stale and proxy_cache_lock, `.crate` files long-lived.

- 2026-12-10 — proxy is nginx `proxy_cache` with a static `config.json`
  whose `dl` points back at the proxy, because t31 left the software open and
  no packaged registry was verified to proxy the sparse protocol.

## Verification

- Phase 1: observed before the push: `kubectl kustomize` builds `apps/packages` (18 objects) and `apps/greengate-gates` (24); a server-side dry run creates the four proxy objects; wk-3 had 991 GiB free of 1905 GiB; the nginx image ships `/etc/ssl/certs/ca-certificates.crt`. The checks after the merge, which Phase 3 runs and the Resolution records: `cargo fetch`
  from a pod in `greengate-gates` through the proxy → crates arrive; a direct
  fetch of `static.crates.io` from the same pod fails.
- Phase 2 and 3, observed after the merge (details in the ticket Resolution): the pod's `rustc --version` is `1.94.1`; `cargo test` fetched crates only through the proxy (397 HIT, 217 MISS) while `static.crates.io` direct timed out; Cargo.lock holds 125 registry sources and no git source; cold 1m52s compile, warm 12 s, whole run 585 s cold and 499 s warm, three runs' I/O and CPU recorded; the `target/` is 2.1 GB.

## Outcome

Shipped: homelab PR #1604 (proxy, egress, image with the toolchain) and the measured table in the ticket. The cache works but the tests, not the compile, take the time, and 82 tests fail in the image for missing `ps`/`pgrep`; so t34 waits for `procps` and more CPU. Surprises: two preemptions of the `gate-batch` pod by CI runner pods, slow first DNS lookups, memory peak at the 4Gi cap.

## Implementation review

- implementation-review (homelab, round 1 and delta): approve-with-changes; the TLS verify, plan ticks, and verification results fixed; DL3008 pragmas kept with reasons (`deliberate`: the repo ignores it the same way elsewhere).
- code-review platform (homelab, round 1 and delta): approve-with-changes, then approve; six findings fixed.

<!-- panel: repos=relais,homelab reviewers=backend,platform body-sha=e69f8c0dae23 -->
